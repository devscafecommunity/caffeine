// Lua's side of the table of scripted functions: every function of `Api::functions()` becomes
// `caffeine.<namespace>.<name>`.

#include "script/ScriptApi.hpp"

#include <sol/sol.hpp>

namespace Caffeine::Script {

namespace {

/// A list is a table read from 1 up to its length; tables inside a list are not followed.
Api::Value read(lua_State* L, int index, bool insideList = false) {
    switch (lua_type(L, index)) {
        case LUA_TBOOLEAN: return Api::Value::fromBoolean(lua_toboolean(L, index) != 0);
        case LUA_TNUMBER:
            return lua_isinteger(L, index) ? Api::Value::fromInteger(lua_tointeger(L, index))
                                           : Api::Value::fromNumber(lua_tonumber(L, index));
        case LUA_TSTRING: {
            size_t length = 0;
            const char* text = lua_tolstring(L, index, &length);
            return Api::Value::fromText(std::string(text, length));
        }
        case LUA_TTABLE: {
            Api::Value list;
            list.kind = Api::Value::Kind::List;
            if (insideList) return list;
            const int table = lua_absindex(L, index);
            const lua_Unsigned length = lua_rawlen(L, table);
            list.list.reserve(length);
            for (lua_Unsigned i = 1; i <= length; ++i) {
                lua_rawgeti(L, table, static_cast<lua_Integer>(i));
                list.list.push_back(read(L, -1, true));
                lua_pop(L, 1);
            }
            return list;
        }
        default: return {};
    }
}

sol::object write(lua_State* L, const Api::Value& value) {
    using Kind = Api::Value::Kind;
    switch (value.kind) {
        case Kind::Number: return sol::make_object(L, value.number);
        case Kind::Integer: return sol::make_object(L, value.integer);
        case Kind::Boolean: return sol::make_object(L, value.boolean);
        case Kind::Text: return sol::make_object(L, value.text);
        case Kind::List: {
            sol::table list = sol::state_view(L).create_table(static_cast<int>(value.list.size()), 0);
            for (size_t i = 0; i < value.list.size(); ++i) list[i + 1] = write(L, value.list[i]);
            return list;
        }
        case Kind::Nil: break;
    }
    return sol::make_object(L, sol::lua_nil);
}

}  // namespace

/// Call it after the hand-written bindings: some of them replace a namespace's table when they start.
void registerTableBindings(sol::state& lua, Api::Host* host) {
    sol::table root = lua["caffeine"].get_or_create<sol::table>();
    for (const Api::Function& function : Api::functions()) {
        sol::table area = root[function.area].get_or_create<sol::table>();
        area[function.name] = [&function, host](sol::this_state state, sol::variadic_args given) -> sol::object {
            Api::Args args;
            for (const auto& argument : given) args.push(read(state, argument.stack_index()));
            return write(state, function.call(*host, args));
        };
    }
}

}  // namespace Caffeine::Script
