// The table of scripted functions (src/caffeine/script/ScriptApi.hpp): one declaration and one
// implementation per function, reached from Lua and from Dryad alike.

#include "catch.hpp"

#include "../src/caffeine/ecs/Components.hpp"
#include "../src/caffeine/ecs/World.hpp"
#include "../src/caffeine/events/EventBus.hpp"
#include "../src/caffeine/input/InputManager.hpp"
#include "../src/caffeine/runtime/GameStateStack.hpp"
#include "../src/caffeine/runtime/PlayClock.hpp"
#include "../src/caffeine/script/ScriptApi.hpp"
#include "../src/caffeine/script/ScriptEngine.hpp"
#ifdef CF_HAS_DRYAD
#include "../src/caffeine/script/DryadHost.hpp"
#endif

#include <cmath>
#include <cstdio>
#include <fstream>
#include <limits>
#include <set>
#include <string>

using namespace Caffeine;
using namespace Caffeine::Script;

namespace {

/// Runs `code` as the `onCreate` of a new entity and gives back where the script left it.
Vec3 runLua(const char* code, const char* name) {
    ECS::World world;
    Input::InputManager input;
    Events::EventBus events;
    ScriptEngine engine;
    REQUIRE(engine.init({&world, &input, &events}));
    REQUIRE(engine.loadString(code, name));
    ECS::Entity entity = world.create("Scripted");
    REQUIRE(engine.callOnCreate(name, entity));
    const auto* transform = entity.get<ECS::Transform>();
    REQUIRE(transform != nullptr);
    const Vec3 position = transform->position;
    engine.shutdown();
    return position;
}

#ifdef CF_HAS_DRYAD
Vec3 runDryad(const char* code, const std::string& path) {
    {
        std::ofstream out(path);
        out << code;
    }
    ECS::World world;
    DryadHost host;
    host.setWorld(&world);
    ECS::Entity entity = world.create("Scripted");
    std::string error;
    const bool loaded = host.load(path, &error);
    INFO(error);
    REQUIRE(loaded);
    const bool ran = host.call(path, "onCreate", entity, 0.016f, &error);
    INFO(error);
    REQUIRE(ran);
    std::remove(path.c_str());
    const auto* transform = entity.get<ECS::Transform>();
    REQUIRE(transform != nullptr);
    return transform->position;
}
#endif

void resetGlobals() {
    Runtime::GameStateStack::instance().clear();
    Runtime::PlayClock::instance().reset();
}

}  // namespace

TEST_CASE("Every function of the script table is well formed", "[script][table]") {
    const auto table = Api::functions();
    REQUIRE(table.size() >= 32);
    std::set<std::string> lua, dryad;
    for (const Api::Function& function : table) {
        INFO(function.lua);
        CHECK(std::string(function.lua) == std::string("caffeine.") + function.area + "." + function.name);
        CHECK(std::string(function.dryad).rfind("caffeine_", 0) == 0);
        CHECK(function.params.size() <= Api::kMaxParams);
        CHECK(function.call != nullptr);
        // A function that gives nothing back and changes nothing does nothing.
        CHECK((function.returns != Api::Type::None || function.acts));
        CHECK(lua.insert(function.lua).second);
        CHECK(dryad.insert(function.dryad).second);
    }
}

TEST_CASE("Every function of the script table is in Lua and in Dryad", "[script][table]") {
    ECS::World world;
    Input::InputManager input;
    Events::EventBus events;
    ScriptEngine engine;
    REQUIRE(engine.init({&world, &input, &events}));
    std::set<std::string> lua;
    for (const auto& name : engine.apiNames()) lua.insert(name);
#ifdef CF_HAS_DRYAD
    std::set<std::string> dryad;
    for (const auto& name : DryadHost::nativeNames()) dryad.insert(name);
#endif
    for (const Api::Function& function : Api::functions()) {
        INFO(function.lua);
        CHECK(lua.count(function.lua) == 1);
#ifdef CF_HAS_DRYAD
        CHECK(dryad.count(function.dryad) == 1);
#endif
    }
    engine.shutdown();
}

TEST_CASE("Values of the script table read as the type asked for, never as an error", "[script][table]") {
    using Api::Value;
    CHECK(Value::fromInteger(7).asNumber() == 7.0);
    CHECK(Value::fromNumber(7.9).asInteger() == 7);
    CHECK(Value::fromBoolean(true).asInteger() == 1);
    CHECK(Value::fromNumber(2.0).asBoolean());
    CHECK_FALSE(Value::fromInteger(0).asBoolean());
    CHECK(Value::fromText("hi").asText() == "hi");

    // Another kind, or nothing, is the neutral value.
    CHECK(Value().asNumber() == 0.0);
    CHECK(Value().asText().empty());
    CHECK(Value::fromText("12").asNumber() == 0.0);
    CHECK(Value::fromNumber(3.0).asText().empty());
    CHECK(Value::fromNumber(3.0).asEntities().empty());

    // No integer for what does not fit in one.
    CHECK(Value::fromNumber(std::nan("")).asInteger() == 0);
    CHECK(Value::fromNumber(1e300).asInteger() == 0);
    CHECK(Value::fromNumber(-1e300).asInteger() == 0);

    // An entity id is a positive 32-bit number; anything else is "no entity".
    CHECK(Value::fromInteger(42).asEntity() == 42u);
    CHECK(Value::fromInteger(-1).asEntity() == 0u);
    CHECK(Value::fromInteger(static_cast<i64>(std::numeric_limits<u32>::max()) + 1).asEntity() == 0u);

    const Value ids = Value::fromEntities({3, 5, 8});
    CHECK(ids.asEntities() == std::vector<u32>{3, 5, 8});
    CHECK(ids.asNumbers() == std::vector<f64>{3.0, 5.0, 8.0});
    CHECK(Value::fromTexts({"a", "b"}).asTexts() == std::vector<std::string>{"a", "b"});

    // Arguments past the last one a function can take are dropped; a missing one is nil.
    Api::Args args;
    for (size_t i = 0; i < Api::kMaxParams + 4; ++i) args.push(Value::fromInteger(static_cast<i64>(i)));
    CHECK(args.size() == Api::kMaxParams);
    CHECK(args.at(Api::kMaxParams).kind == Value::Kind::Nil);
}

// The same steps in each language. Each adds one digit to the score, so a wrong answer shows which.
static const char* kLuaSteps = R"(
    function onCreate(eid)
        local score = 0
        local a = caffeine.world.create()
        local b = caffeine.world.create()
        caffeine.entity.setName(a, "Coin")
        caffeine.entity.setName(b, "Coin")
        if caffeine.entity.isAlive(a) and not caffeine.entity.isAlive(999999) then score = score + 1 end
        local coins = caffeine.entity.findAll("Coin")
        if #coins == 2 and coins[1] == a and coins[2] == b then score = score + 10 end
        caffeine.gameState.push("menu")
        if caffeine.gameState.top() == "menu" then score = score + 100 end
        if caffeine.gameState.pop() and not caffeine.gameState.pop() then score = score + 1000 end
        caffeine.time.setSeed(77)
        if caffeine.time.seed() == 77 then score = score + 10000 end
        caffeine.random.setSeed(5)
        local first = caffeine.random.int(1, 6)
        caffeine.random.setSeed(5)
        if first == caffeine.random.int(1, 6) and first >= 1 and first <= 6 then score = score + 100000 end
        caffeine.world.setTransform(eid, {x = score, y = first})
    end
)";

TEST_CASE("Functions of the script table give the same answers in Lua and in Dryad", "[script][table]") {
    resetGlobals();
    const Vec3 lua = runLua(kLuaSteps, "table_steps.lua");
    CHECK(lua.x == Approx(111111.0f));
#ifdef CF_HAS_DRYAD
    resetGlobals();
    const Vec3 dryad = runDryad(R"(
        function onCreate(entity, dt) {
            let score = 0;
            let a = caffeine_world_create();
            let b = caffeine_world_create();
            caffeine_entity_set_name(a, "Coin");
            caffeine_entity_set_name(b, "Coin");
            if (caffeine_entity_is_alive(a) && !caffeine_entity_is_alive(999999)) { score = score + 1; }
            let coins = caffeine_entity_find_all("Coin");
            if (__runtime_array_length(coins) == 2 && coins[0] == a && coins[1] == b) { score = score + 10; }
            caffeine_game_state_push("menu");
            if (caffeine_game_state_top() == "menu") { score = score + 100; }
            if (caffeine_game_state_pop() && !caffeine_game_state_pop()) { score = score + 1000; }
            caffeine_time_set_seed(77);
            if (caffeine_time_seed() == 77) { score = score + 10000; }
            caffeine_random_set_seed(5);
            let first = caffeine_random_int(1, 6);
            caffeine_random_set_seed(5);
            if (first == caffeine_random_int(1, 6) && first >= 1 && first <= 6) { score = score + 100000; }
            caffeine_set_position(entity, score, first, 0);
        }
    )", "table_steps.dyd");
    CHECK(dryad.x == Approx(111111.0f));
    // The same generator and the same seed: the same roll.
    CHECK(dryad.y == lua.y);
#endif
    resetGlobals();
}

TEST_CASE("A wrong or missing argument reads as the neutral value in both languages", "[script][table]") {
    const Vec3 lua = runLua(R"(
        function onCreate(eid)
            local score = 0
            if caffeine.entity.name() == "" then score = score + 1 end
            if caffeine.entity.find(42) == 0 then score = score + 10 end
            if caffeine.hierarchy.setParent("x", {}) == false then score = score + 100 end
            if #caffeine.entity.findAll(nil) == 0 then score = score + 1000 end
            if caffeine.random.int("a", "b") == 0 then score = score + 10000 end
            caffeine.world.setTransform(eid, {x = score, y = 0})
        end
    )", "table_neutral.lua");
    CHECK(lua.x == Approx(11111.0f));
#ifdef CF_HAS_DRYAD
    const Vec3 dryad = runDryad(R"(
        function onCreate(entity, dt) {
            let score = 0;
            if (caffeine_entity_name() == "") { score = score + 1; }
            if (caffeine_entity_find(42) == 0) { score = score + 10; }
            if (!caffeine_hierarchy_set_parent("x", "y")) { score = score + 100; }
            if (__runtime_array_length(caffeine_entity_find_all(7)) == 0) { score = score + 1000; }
            if (caffeine_random_int("a", "b") == 0) { score = score + 10000; }
            caffeine_set_position(entity, score, 0, 0);
        }
    )", "table_neutral.dyd");
    CHECK(dryad.x == Approx(11111.0f));
#endif
}

TEST_CASE("Whole numbers of the script table reach Lua as integers", "[script][table]") {
    // An id or a count printed by a script reads "3", not "3.0".
    const Vec3 lua = runLua(R"(
        function onCreate(eid)
            local score = 0
            local a = caffeine.world.create()
            caffeine.entity.setName(a, "Coin")
            if math.type(caffeine.entity.find("Coin")) == "integer" then score = score + 1 end
            if math.type(caffeine.hierarchy.childCount(a)) == "integer" then score = score + 10 end
            if math.type(caffeine.time.frame()) == "integer" then score = score + 100 end
            if math.type(caffeine.random.value()) == "float" then score = score + 1000 end
            caffeine.world.setTransform(eid, {x = score, y = 0})
        end
    )", "table_integers.lua");
    CHECK(lua.x == Approx(1111.0f));
}
