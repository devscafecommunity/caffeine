// `entity`, `hierarchy` and `random`: names, parent links and the deterministic generator.

#include "script/ScriptApiGenerated.hpp"
#include "script/ScriptWorldApi.hpp"

namespace Caffeine::Script::Api::Impl {

namespace W = WorldApi;

// ── entity ──────────────────────────────────────────────────────────────────────────────────

std::string entity_name(Host& host, u32 entity) { return W::nameOf(host.world, entity); }

bool entity_setName(Host& host, u32 entity, const std::string& name) { return W::setName(host.world, entity, name); }

u32 entity_find(Host& host, const std::string& name) { return W::find(host.world, name); }

std::vector<u32> entity_findAll(Host& host, const std::string& name) { return W::findAll(host.world, name); }

bool entity_isAlive(Host& host, u32 entity) {
    ECS::Entity found;
    return W::alive(host.world, entity, found);
}

// ── hierarchy ───────────────────────────────────────────────────────────────────────────────

u32 hierarchy_parent(Host& host, u32 entity) { return W::parentOf(host.world, entity); }

bool hierarchy_setParent(Host& host, u32 entity, u32 parent) { return W::setParent(host.world, entity, parent); }

bool hierarchy_detach(Host& host, u32 entity) { return W::setParent(host.world, entity, 0); }

std::vector<u32> hierarchy_children(Host& host, u32 entity) { return W::childrenOf(host.world, entity); }

i64 hierarchy_childCount(Host& host, u32 entity) {
    return static_cast<i64>(W::childrenOf(host.world, entity).size());
}

u32 hierarchy_root(Host& host, u32 entity) { return W::rootOf(host.world, entity); }

// ── random ──────────────────────────────────────────────────────────────────────────────────

void random_setSeed(Host&, i64 seed) { W::Rng::instance().seed(static_cast<u64>(seed)); }

f64 random_value(Host&) { return W::Rng::instance().next01(); }

f64 random_range(Host&, f64 min, f64 max) { return W::Rng::instance().range(min, max); }

i64 random_int(Host&, i64 min, i64 max) { return W::Rng::instance().integer(min, max); }

bool random_chance(Host&, f64 p) { return W::Rng::instance().chance(p); }

}  // namespace Caffeine::Script::Api::Impl
