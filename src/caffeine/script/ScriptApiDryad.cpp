// Dryad's side of the table of scripted functions: every function of `Api::functions()` becomes the
// native named in its `dryad` field (`caffeine_<namespace>_<name>`).

#include "script/DryadNatives.hpp"
#include "script/ScriptApi.hpp"

namespace Caffeine::Script {

namespace {

/// Arrays inside an array are not followed.
Api::Value read(const dryad::Value& value, bool insideList = false) {
    if (value.is_boolean()) return Api::Value::fromBoolean(value.as_boolean());
    if (value.is_integer()) return Api::Value::fromInteger(static_cast<i64>(value.as_integer()));
    if (value.is_float()) return Api::Value::fromNumber(value.as_float());
    if (value.is_string()) return Api::Value::fromText(value.as_string());
    if (!value.is_array()) return {};
    Api::Value list;
    list.kind = Api::Value::Kind::List;
    if (insideList) return list;
    const size_t length = value.array_length();
    list.list.reserve(length);
    for (size_t i = 0; i < length; ++i) list.list.push_back(read(value.array_get(i), true));
    return list;
}

dryad::Value write(const Api::Value& value) {
    using Kind = Api::Value::Kind;
    switch (value.kind) {
        case Kind::Number: return dryad::Value(value.number);
        case Kind::Integer: return dryad::Value(static_cast<int64_t>(value.integer));
        case Kind::Boolean: return dryad::Value(value.boolean);
        case Kind::Text: return dryad::Value(value.text);
        case Kind::List: {
            dryad::Value list = dryad::Value::create_array();
            for (const Api::Value& item : value.list) list.array_push(write(item));
            return list;
        }
        case Kind::Nil: break;
    }
    return dryad::Value();
}

}  // namespace

void bindTableNatives(dryad::Interpreter& interp, Api::Host* host) {
    for (const Api::Function& function : Api::functions()) {
        defineNative(interp, function.dryad, [&function, host](const std::vector<dryad::Value>& given) {
            Api::Args args;
            for (const dryad::Value& argument : given) args.push(read(argument));
            return write(function.call(*host, args));
        });
    }
}

}  // namespace Caffeine::Script
