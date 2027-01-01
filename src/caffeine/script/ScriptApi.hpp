#pragma once

// The table of scripted functions.
//
// A function is declared once, in `src/caffeine/script/api/<namespace>.json` (its names, typed
// parameters, result and the text of the reference), and implemented once, as
// `Api::Impl::<namespace>_<name>`. `scripts/gen-script-api.py` writes the table that joins the two.
// Lua (`ScriptApiLua.cpp`), Dryad (`ScriptApiDryad.cpp`), the node editor and the reference all read
// it, so a function of the table cannot exist in one language only, or take other arguments there.

#include "core/Types.hpp"

#include <span>
#include <string>
#include <vector>

namespace Caffeine::ECS { class World; }

namespace Caffeine::Script::Api {

/// What a function takes and gives back. Both languages and the node editor know exactly these.
enum class Type : u8 {
    None,      // no result
    Number,    // f64
    Integer,   // i64
    Boolean,   // bool
    Text,      // std::string
    Entity,    // u32, 0 for none
    Numbers,   // std::vector<f64>
    Texts,     // std::vector<std::string>
    Entities,  // std::vector<u32>
};

/// A value on its way between a script and the engine.
///
/// Reading never fails: a value of another kind, or none at all, reads as the neutral value of the
/// type asked for (0, false, empty), so a script that passes the wrong thing cannot bring the engine down.
struct Value {
    enum class Kind : u8 { Nil, Number, Integer, Boolean, Text, List };

    Kind kind = Kind::Nil;
    bool boolean = false;
    f64 number = 0.0;
    i64 integer = 0;
    std::string text;
    std::vector<Value> list;

    static Value fromNumber(f64 value);
    static Value fromInteger(i64 value);
    static Value fromBoolean(bool value);
    static Value fromText(std::string value);
    static Value fromEntity(u32 value);
    static Value fromNumbers(const std::vector<f64>& values);
    static Value fromTexts(const std::vector<std::string>& values);
    static Value fromEntities(const std::vector<u32>& values);

    f64 asNumber() const;
    i64 asInteger() const;
    bool asBoolean() const;
    const std::string& asText() const;
    u32 asEntity() const;
    std::vector<f64> asNumbers() const;
    std::vector<std::string> asTexts() const;
    std::vector<u32> asEntities() const;
};

/// The most parameters a function of the table takes.
inline constexpr size_t kMaxParams = 12;

/// The arguments of one call. Arguments past the last parameter are dropped; a missing one reads as nil.
class Args {
public:
    void push(Value value) {
        if (m_count < kMaxParams) m_values[m_count++] = std::move(value);
    }
    size_t size() const { return m_count; }
    const Value& at(size_t index) const {
        static const Value nil;
        return index < m_count ? m_values[index] : nil;
    }

private:
    Value m_values[kMaxParams];
    size_t m_count = 0;
};

/// The engine objects a function may use. Each script host owns one and keeps it current.
struct Host {
    ECS::World* world = nullptr;
};

struct Param {
    const char* name;
    Type type;
};

struct Function {
    const char* area;   // "hierarchy"
    const char* name;   // "setParent"
    const char* lua;    // "caffeine.hierarchy.setParent"
    const char* dryad;  // "caffeine_hierarchy_set_parent"
    Type returns;
    /// Changes something, as opposed to only reading: a node graph runs it in its chain of steps.
    bool acts;
    std::vector<Param> params;
    Value (*call)(Host& host, const Args& args);
};

/// Every function of the table, in the order of the registry.
std::span<const Function> functions();

}  // namespace Caffeine::Script::Api
