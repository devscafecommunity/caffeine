#pragma once
#include "core/Types.hpp"
#include "math/Vec3.hpp"
#include "math/Vec4.hpp"

namespace Caffeine::ECS {
using namespace Caffeine;

struct LightComponent {
    Vec4 color = Vec4(1.0f, 1.0f, 1.0f, 1.0f);
    f32 intensity = 1.0f;
};

struct DirectionalLightComponent {
    f32 shadowDistance = 100.0f;
    bool castShadows = true;
};

struct PointLightComponent {
    f32 radius = 10.0f;
    bool castShadows = false;
};

struct SpotLightComponent {
    f32 radius = 10.0f;
    f32 angle = 45.0f;
    bool castShadows = false;
};

/// A rectangle that shines from its whole surface along the entity's -Z: windows, panels, softboxes. The entity's scale
/// multiplies its size, and the light's intensity is the radiance of the rectangle (the unit of an emissive material).
struct AreaLightComponent {
    f32 width = 1.0f;   ///< metres, along X
    f32 height = 1.0f;  ///< metres, along Y
    f32 shadowDistance = 30.0f;
    bool castShadows = true;
};

}  // namespace Caffeine::ECS
