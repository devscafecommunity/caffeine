#version 450

// Shadow depth for instanced vegetation: the model matrix comes from the instance stream (4 vec4 at locations 4 to 7), the wind weight from the colour stream.
// Keep in sync with shadow_depth.vert and scene_foliage_instanced.vert.

layout(location = 0) in vec3 aPosition;
layout(location = 1) in vec3 aNormal;
layout(location = 2) in vec2 aTexCoord;
layout(location = 3) in vec4 aTangent;
layout(location = 4) in vec4 aModel0;
layout(location = 5) in vec4 aModel1;
layout(location = 6) in vec4 aModel2;
layout(location = 7) in vec4 aModel3;
layout(location = 8) in vec4 aColor; // third stream: rgb tint, a flutter weight

layout(set = 1, binding = 0) uniform ShadowUBO {
    mat4 uMVP;  // the light's view-projection: the model matrices are per instance
    mat4 uModel;
    vec4 uLightPos;
    int uMode; // 0 = linear distance (point), 1 = NDC depth (directional/spot)
    vec4 uWind;
} ubo;

layout(location = 0) out vec4 v_depth;  // xyz from the light, w 0 = store that distance, 1 = store the depth
layout(location = 1) out vec2 v_uv;

// Foliage wind (shared by the colour, instanced and shadow vertex shaders; keep in sync).
// `wind` = strength per metre of height above the object's origin, speed, flutter, time.
// `flutterMask` is the painted per-vertex weight of the fast shimmer (1 without a colour stream):
// the lean follows the object so leaves stay on their branches, only the flutter is painted.
// Returns a world-space offset: a slow gust that leans the crown along the wind, phased per
// object so a forest does not move in lockstep, plus fast per-vertex flutter for leaves.
vec3 windOffset(vec3 world, vec3 origin, vec4 wind, float flutterMask) {
    if (wind.x <= 0.0 && wind.z <= 0.0) return vec3(0.0);
    float h = max(world.y - origin.y, 0.0);
    float t = wind.w * wind.y;
    float phase = dot(origin.xz, vec2(0.37, 0.23));
    float gust = 0.55 + 0.45 * sin(t * 0.8 + phase) + 0.30 * sin(t * 2.1 + phase * 1.7)
               + 0.15 * sin(t * 4.7 + phase * 2.9);
    vec2 dir = vec2(0.86, 0.51);
    vec3 off = vec3(dir.x, 0.0, dir.y) * (wind.x * h * h / (h + 1.5) * gust * 1.6);
    float f = wind.z * 0.06 * (0.4 + 0.6 * gust);
    vec3 p = world * 2.3;
    off += flutterMask * f * vec3(sin(t * 7.0 + p.x + p.z * 1.3), 0.5 * sin(t * 9.0 + p.y * 2.0 + p.x),
                    cos(t * 6.0 + p.z + p.y * 1.1));
    return off;
}

void main() {
    // The last row carries the instance's colour (see scene_instanced.vert), which a shadow does not need.
    mat4 model = mat4(vec4(aModel0.xyz, 0.0), vec4(aModel1.xyz, 0.0), vec4(aModel2.xyz, 0.0), vec4(aModel3.xyz, 1.0));
    vec4 world = model * vec4(aPosition, 1.0);
    if (ubo.uWind.x > 0.0 || ubo.uWind.z > 0.0) {
        world.xyz += windOffset(world.xyz, model[3].xyz, ubo.uWind, aColor.a);
    }
    vec4 clip = ubo.uMVP * world;
    v_depth = vec4(world.xyz - ubo.uLightPos.xyz, ubo.uMode == 0 ? 0.0 : 1.0);
    v_uv = aTexCoord;
    gl_Position = clip;
}
