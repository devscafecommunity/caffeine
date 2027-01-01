// `time` and `gameState`: the play clock and the stack of named game states.

#include "script/ScriptApiGenerated.hpp"

#include "runtime/GameStateStack.hpp"
#include "runtime/PlayClock.hpp"

namespace Caffeine::Script::Api::Impl {

namespace {
Runtime::PlayClock& playClock() { return Runtime::PlayClock::instance(); }
Runtime::GameStateStack& states() { return Runtime::GameStateStack::instance(); }
}  // namespace

// ── time ────────────────────────────────────────────────────────────────────────────────────

f64 time_delta(Host&) { return playClock().deltaTime(); }

void time_setTimeScale(Host&, f64 scale) { playClock().setTimeScale(static_cast<f32>(scale)); }

f64 time_unscaledDelta(Host&) { return playClock().unscaledDeltaTime(); }

f64 time_time(Host&) { return playClock().time(); }

f64 time_fixedDelta(Host&) { return playClock().fixedDeltaTime(); }

f64 time_timeScale(Host&) { return playClock().timeScale(); }

bool time_paused(Host&) { return playClock().paused(); }

void time_setPaused(Host&, bool paused) { playClock().setPaused(paused); }

i64 time_frame(Host&) { return static_cast<i64>(playClock().frame()); }

i64 time_seed(Host&) { return static_cast<i64>(playClock().randomSeed()); }

void time_setSeed(Host&, i64 seed) { playClock().setRandomSeed(static_cast<u32>(seed)); }

// ── gameState ───────────────────────────────────────────────────────────────────────────────

void gameState_push(Host&, const std::string& id) { states().push(id); }

bool gameState_pop(Host&) { return states().pop(); }

std::string gameState_top(Host&) { return states().top(); }

bool gameState_pause(Host&) { return states().pauseTop(); }

bool gameState_resume(Host&) { return states().resumeTop(); }

}  // namespace Caffeine::Script::Api::Impl
