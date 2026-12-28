#version 450

// Depth of terrain plants before they are lit: only cuts the leaf out of its card, exactly as scene_lit.frag does.
// Leaves lie many deep in a crown, and lighting the hidden ones was most of the cost of a forest.

layout(location = 2) in vec2 v_texCoord;

layout(set = 2, binding = 0) uniform sampler2D uAlbedoMap;
layout(set = 3, binding = 0) uniform PlantDepthUBO {
    vec4 uCutout;  // x alpha cutoff (0 = solid), y opacity of the material
    vec4 uUv;      // xy tiling, zw offset
} plant;

void main() {
    if (plant.uCutout.x <= 0.0) return;
    float opacity = clamp(texture(uAlbedoMap, v_texCoord * plant.uUv.xy + plant.uUv.zw).a * plant.uCutout.y, 0.0, 1.0);
    if (opacity < plant.uCutout.x) discard;
}
