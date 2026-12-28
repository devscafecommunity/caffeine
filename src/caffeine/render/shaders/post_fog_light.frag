#version 450
#extension GL_GOOGLE_include_directive : require

// The light the fog catches: every ray walks through the air of the weather's height fog and asks the shadow maps, at
// each step, whether the sun and the lamps reach it. Half resolution; the steps are shifted in a 4 x 4 pattern that the
// composite averages away exactly.

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 outColor;

layout(set = 2, binding = 0) uniform sampler2D uDepth;
layout(set = 2, binding = 1) uniform sampler2D uSunShadow;
layout(set = 2, binding = 2) uniform sampler2D uLampShadow0;
layout(set = 2, binding = 3) uniform sampler2D uLampShadow1;

layout(std140, set = 3, binding = 0) uniform FogLightUBO {
    mat4 uInvViewProj;
    mat4 uView;
    mat4 uSunVP[4];
    mat4 uLampVP[2];
    vec4 uSunSplits;     // xyz far end of the first three cascades, w cascades (0 = the sun has no shadow map)
    vec4 uCamera;
    vec4 uFog;           // density per metre, height falloff, base height, start distance
    vec4 uParams;        // strength, metres walked, forward scattering, max opacity
    vec4 uSunDir;        // towards the sun
    vec4 uSunColor;
    vec4 uCounts;        // spot lights, area lights
    vec4 uSpotPosition[4];   // w range
    vec4 uSpotDirection[4];  // w cosine of the half angle
    vec4 uSpotColor[4];      // w shadow map (-1 = none)
    vec4 uAreaCentre[4];     // w shadow map (-1 = none)
    vec4 uAreaRight[4];
    vec4 uAreaUp[4];
    vec4 uAreaColor[4];
} fog;

#include "area_light.glsl"

const int kSteps = 32;
const float kSkyDistance = 8000.0;  // as the composite takes the sky

// How much light turns towards the eye, 1 on average over all directions (Henyey-Greenstein).
float phase(float cosine, float g) {
    return (1.0 - g * g) / pow(max(1.0 + g * g - 2.0 * g * cosine, 1e-3), 1.5);
}

float densityAt(float y) {
    return fog.uFog.x * exp(-clamp(fog.uFog.y * (y - fog.uFog.z), -20.0, 40.0));
}

bool shadowed(sampler2D map, vec3 ndc, vec2 tile, float scale) {
    vec2 uv = vec2(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    return textureLod(map, (clamp(uv, 0.0005, 0.9995) + tile) * scale, 0.0).r < ndc.z - 0.0005;
}

float sunVisible(vec3 p) {
    int count = int(fog.uSunSplits.w);
    if (count < 1) return 1.0;
    float depth = abs((fog.uView * vec4(p, 1.0)).z);
    int cascade = 0;
    for (int i = 0; i < min(count - 1, 3); ++i) cascade += depth >= fog.uSunSplits[i] ? 1 : 0;
    vec4 clip = fog.uSunVP[cascade] * vec4(p, 1.0);
    vec3 ndc = clip.xyz / max(clip.w, 1e-5);
    if (any(greaterThan(abs(ndc.xy), vec2(1.0))) || ndc.z < 0.0 || ndc.z > 1.0) return 1.0;
    vec2 tile = count > 1 ? vec2(float(cascade % 2), float(cascade / 2)) : vec2(0.0);
    return shadowed(uSunShadow, ndc, tile, count > 1 ? 0.5 : 1.0) ? 0.0 : 1.0;
}

float lampVisible(float slot, vec3 p) {
    int map = int(slot);
    if (map < 0) return 1.0;
    vec4 clip = fog.uLampVP[map] * vec4(p, 1.0);
    if (clip.w <= 1e-4) return 1.0;
    vec3 ndc = clip.xyz / clip.w;
    bool blocked = map == 0 ? shadowed(uLampShadow0, ndc, vec2(0.0), 1.0) : shadowed(uLampShadow1, ndc, vec2(0.0), 1.0);
    return blocked ? 0.0 : 1.0;
}

vec3 lampLight(vec3 p, vec3 dir, float g) {
    vec3 sum = vec3(0.0);
    for (int i = 0; i < int(fog.uCounts.x); ++i) {
        vec3 to = fog.uSpotPosition[i].xyz - p;
        float dist = max(length(to), 1e-3);
        float range = 1.0 - dist / max(fog.uSpotPosition[i].w, 0.05);
        if (range <= 0.0) continue;
        vec3 l = to / dist;
        float edge = fog.uSpotDirection[i].w;
        float cone = smoothstep(edge, mix(edge, 1.0, 0.15), dot(-l, normalize(fog.uSpotDirection[i].xyz)));
        if (cone <= 0.0) continue;
        sum += fog.uSpotColor[i].rgb * (cone * range * range * phase(dot(dir, l), g) * lampVisible(fog.uSpotColor[i].w, p));
    }
    for (int i = 0; i < int(fog.uCounts.y); ++i) {
        vec3 seen = areaVector(p, fog.uAreaCentre[i].xyz, fog.uAreaRight[i].xyz, fog.uAreaUp[i].xyz);
        float size = length(seen);
        if (size < 1e-4) continue;
        sum += fog.uAreaColor[i].rgb * (size * phase(dot(dir, seen / size), g) * lampVisible(fog.uAreaCentre[i].w, p));
    }
    return sum;
}

void main() {
    float depth = textureLod(uDepth, v_uv, 0.0).r;
    vec4 world = fog.uInvViewProj * vec4(v_uv.x * 2.0 - 1.0, 1.0 - v_uv.y * 2.0, depth, 1.0);
    vec3 ray = world.xyz / world.w - fog.uCamera.xyz;
    float dist = max(length(ray), 1e-4);
    vec3 dir = ray / dist;
    if (depth >= 0.99999) dist = kSkyDistance;

    float start = min(fog.uFog.w, dist);
    float end = max(min(dist, fog.uParams.y), start);
    ivec2 cell = ivec2(gl_FragCoord.xy) & 3;
    float shift = (float((cell.x * 4 + cell.y) * 7 % 16) + 0.5) / 16.0;
    float g = fog.uParams.z;
    float sunPhase = phase(dot(dir, fog.uSunDir.xyz), g);

    vec3 light = vec3(0.0);
    float through = 1.0;
    for (int i = 0; i < kSteps; ++i) {
        // Steps grow with the distance: shafts near the eye need the detail.
        float a = float(i) / float(kSteps);
        float b = float(i + 1) / float(kSteps);
        float from = mix(start, end, a * a);
        float to = mix(start, end, b * b);
        vec3 p = fog.uCamera.xyz + dir * mix(from, to, shift);
        float kept = exp(-densityAt(p.y) * (to - from));
        vec3 lit = fog.uSunColor.rgb * (sunPhase * sunVisible(p)) + lampLight(p, dir, g);
        light += lit * (through * (1.0 - kept));
        through *= kept;
    }
    // Beyond the walk the sun is taken as unblocked, so the far haze keeps its glow.
    if (dist > end) {
        float y = fog.uCamera.y + dir.y * end;
        float k = fog.uFog.y * dir.y;
        float far = dist - end;
        float path = abs(k) < 1e-5 ? far : (1.0 - exp(clamp(-k * far, -40.0, 40.0))) / k;
        light += fog.uSunColor.rgb * (sunPhase * through * (1.0 - exp(-densityAt(y) * max(path, 0.0))));
    }
    // A quarter: the engine's light colours leave out pi, and the phase is per 4 pi.
    outColor = vec4(min(light * (0.25 * fog.uParams.x * fog.uParams.w), vec3(64.0)), 1.0);
}
