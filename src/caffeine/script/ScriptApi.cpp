#include "script/ScriptApi.hpp"

#include "script/ScriptApiGenerated.hpp"

#include <limits>

namespace Caffeine::Script::Api {

std::span<const Function> functions() {
    static const std::vector<Function> table = {
#include "script/ScriptApiGenerated.entries.inc"
    };
    return table;
}

// ── Values ──────────────────────────────────────────────────────────────────────────────────

Value Value::fromNumber(f64 value) {
    Value out;
    out.kind = Kind::Number;
    out.number = value;
    return out;
}

Value Value::fromInteger(i64 value) {
    Value out;
    out.kind = Kind::Integer;
    out.integer = value;
    return out;
}

Value Value::fromBoolean(bool value) {
    Value out;
    out.kind = Kind::Boolean;
    out.boolean = value;
    return out;
}

Value Value::fromText(std::string value) {
    Value out;
    out.kind = Kind::Text;
    out.text = std::move(value);
    return out;
}

Value Value::fromEntity(u32 value) { return fromInteger(static_cast<i64>(value)); }

namespace {

template <typename T, typename Make>
Value listOf(const std::vector<T>& values, Make make) {
    Value out;
    out.kind = Value::Kind::List;
    out.list.reserve(values.size());
    for (const T& value : values) out.list.push_back(make(value));
    return out;
}

template <typename T, typename Read>
std::vector<T> readList(const Value& value, Read read) {
    std::vector<T> out;
    if (value.kind != Value::Kind::List) return out;
    out.reserve(value.list.size());
    for (const Value& item : value.list) out.push_back(read(item));
    return out;
}

}  // namespace

Value Value::fromNumbers(const std::vector<f64>& values) { return listOf(values, fromNumber); }

Value Value::fromTexts(const std::vector<std::string>& values) {
    return listOf(values, [](const std::string& text) { return fromText(text); });
}

Value Value::fromEntities(const std::vector<u32>& values) { return listOf(values, fromEntity); }

f64 Value::asNumber() const {
    switch (kind) {
        case Kind::Number: return number;
        case Kind::Integer: return static_cast<f64>(integer);
        case Kind::Boolean: return boolean ? 1.0 : 0.0;
        default: return 0.0;
    }
}

i64 Value::asInteger() const {
    switch (kind) {
        case Kind::Integer: return integer;
        case Kind::Boolean: return boolean ? 1 : 0;
        case Kind::Number: {
            // Out of range (and NaN) has no integer: the neutral value, not undefined behaviour.
            const f64 limit = 9223372036854775807.0;
            return number > -limit && number < limit ? static_cast<i64>(number) : 0;
        }
        default: return 0;
    }
}

bool Value::asBoolean() const {
    switch (kind) {
        case Kind::Boolean: return boolean;
        case Kind::Integer: return integer != 0;
        case Kind::Number: return number != 0.0;
        default: return false;
    }
}

const std::string& Value::asText() const {
    static const std::string empty;
    return kind == Kind::Text ? text : empty;
}

u32 Value::asEntity() const {
    const i64 id = asInteger();
    return id > 0 && id <= static_cast<i64>(std::numeric_limits<u32>::max()) ? static_cast<u32>(id) : 0u;
}

std::vector<f64> Value::asNumbers() const {
    return readList<f64>(*this, [](const Value& item) { return item.asNumber(); });
}

std::vector<std::string> Value::asTexts() const {
    return readList<std::string>(*this, [](const Value& item) { return item.asText(); });
}

std::vector<u32> Value::asEntities() const {
    return readList<u32>(*this, [](const Value& item) { return item.asEntity(); });
}

}  // namespace Caffeine::Script::Api
