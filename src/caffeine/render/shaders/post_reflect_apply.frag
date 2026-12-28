#version 450

// Reflections, second pass: averages the rays of post_reflect.frag over neighbours on the same surface and adds them to
// the picture, by the share the surface shader left for them.

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 outColor;

layout(set = 2, binding = 0) uniform sampler2D uScene;
layout(set = 2, binding = 1) uniform sampler2D uDepth;
layout(set = 2, binding = 2) uniform sampler2D uNormalMaterial;
layout(set = 2, binding = 3) uniform sampler2D uWeight;
layout(set = 2, binding = 4) uniform sampler2D uAlbedo;
layout(set = 2, binding = 5) uniform sampler2D uRays;

layout(std140, set = 3, binding = 0) uniform ReflectApplyUBO {
    vec4 uProj;  // x P22, y P23, z smallest weight worth a ray
} ra;

vec3 octDecode(vec2 e) {
    e = e * 2.0 - 1.0;
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    if (n.z < 0.0) n.xy = (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    return normalize(n);
}

float viewDistance(float depth) { return ra.uProj.y / (depth + ra.uProj.x); }

void main() {
    vec3 scene = textureLod(uScene, v_uv, 0.0).rgb;
    outColor = vec4(scene, 1.0);
    float depth = textureLod(uDepth, v_uv, 0.0).r;
    float share = textureLod(uWeight, v_uv, 0.0).a;
    if (depth >= 0.999999 || share < ra.uProj.z) return;

    vec4 surface = textureLod(uNormalMaterial, v_uv, 0.0);
    vec3 n = octDecode(surface.rg);
    float here = viewDistance(depth);
    ivec2 size = textureSize(uRays, 0);
    vec2 at = v_uv * vec2(size) - 0.5;
    ivec2 first = ivec2(floor(at)) - 1;
    vec3 sum = vec3(0.0);
    float total = 0.0;
    for (int i = 0; i < 16; ++i) {
        ivec2 q = clamp(first + ivec2(i % 4, i / 4), ivec2(0), size - 1);
        vec2 uv = (vec2(q) + 0.5) / vec2(size);
        vec4 ray = texelFetch(uRays, q, 0);
        float there = viewDistance(textureLod(uDepth, uv, 0.0).r);
        float same = exp(-abs(there - here) / (0.02 * here + 0.01)) *
                     pow(max(dot(n, octDecode(textureLod(uNormalMaterial, uv, 0.0).rg)), 0.0), 32.0);
        // What a smooth surface mirrors from the screen is sharp: only its nearest rays count.
        float blur = max(1.0 - ray.a, smoothstep(0.03, 0.2, surface.b));
        vec2 off = (vec2(q) - at) / mix(0.6, 4.0, blur);
        float w = same * exp(-dot(off, off)) + 1e-6;
        sum += ray.rgb * w;
        total += w;
    }
    vec3 albedo = max(textureLod(uAlbedo, v_uv, 0.0).rgb, vec3(0.0));
    vec3 metal = albedo / max(dot(albedo, vec3(0.2126, 0.7152, 0.0722)), 1e-3);
    outColor.rgb = scene + sum / total * share * mix(vec3(1.0), metal, surface.a);
}
