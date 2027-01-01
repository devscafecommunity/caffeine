#version 450
#extension GL_GOOGLE_include_directive : require

layout(location = 0) in vec3 v_worldPos;
layout(location = 1) in vec3 v_normal;
layout(location = 2) in vec2 v_texCoord;
layout(location = 3) in vec3 v_tangent;
layout(location = 4) in vec3 v_bitangent;

layout(set = 3, binding = 0) uniform LightingUBO {
    vec4 uCameraPos;
    vec4 uAmbient;
    vec4 uAlbedo;
    float uMetallic;
    float uRoughness;
    float uShininess;
    vec4 uFlags; // x=receiveShadows, y=useNormalMap
    int uDirCount;
    int uPointCount;
    int uSpotCount;
    int uAlignPad;
    vec4 uDirData[4];
    vec4 uDirColor[4];
    vec4 uPointData[4];
    vec4 uPointColor[4];
    vec4 uSpotData[4];
    vec4 uSpotDir[4];
    vec4 uSpotColor[4];
    vec4 uSpotAngle[4];
    vec4 uIblColor;
    vec4 uIblParams;
    vec4 uVolParams;
    vec4 uReflectParams;
    vec4 uExtra;
    mat4 uReflectVP;
    vec4 uEmission;
    vec4 uUvTransform;
    vec4 uMaterialParams;
    vec4 uCoat;
    vec4 uSheen;
    vec4 uIridescence;
    vec4 uMaterialFlags;
    vec4 uSsrParams;
    vec4 uProjParams;
    mat4 uPrevViewProj;
    mat4 uPrevView;
    vec4 uScreen;
    mat4 uViewProj;
    vec4 uReflectPerf;
    vec4 uReflectQuality;
    vec4 uReflectExtra;
    vec4 uFoliage;
    vec4 uModifiers;
    vec4 uModTint;
    vec4 uWater;
    vec4 uCloudShadowA;   // x strength (0 = off), y coverage, z density
    vec4 uCloudShadowB;   // xyz wind offset of the noise, w base altitude
    vec4 uCloudShadowC;   // xyz direction toward the sun, w top altitude
    vec4 uGroundBounce;
    vec4 uCanopyMap;      // xz origin, cells per metre, cells a side
    vec4 uCanopyShade;    // rgb share of the sky's light that gets through closed crowns, w strength (0 = off)
    vec4 uAreaCount;      // x area lights
    vec4 uAreaCentre[4];  // xyz, w shadow map (-1 = none)
    vec4 uAreaRight[4];   // half axes
    vec4 uAreaUp[4];
    vec4 uAreaColor[4];   // rgb radiance
    vec4 uWaterDepth;     // x clarity (m, 0 = off), y shore foam (m), zw projection terms of the scene depth
} lights;

#include "area_light.glsl"

layout(set = 3, binding = 1) uniform ShadowUBO {
    mat4 uDirShadowVP[8];
    vec4 uDirCascadeSplits[2];
    vec4 uDirShadowValid;
    mat4 uCameraView;
    vec4 uPointShadowPos[2];
    vec4 uPointShadowRadius;
    vec4 uPointShadowValid;
    mat4 uSpotShadowVP[2];
    vec4 uSpotShadowPos[2];
    vec4 uSpotShadowParams[2];
    vec4 uSpotShadowValid;
} shadows;

layout(set = 3, binding = 2) uniform TerrainMaterialUBO {
    vec4 uWorldSize;
    vec4 uFlags;
    mat4 uModelInv;
    vec4 uLayerTile[16];  // metres per repeat of each array slice, four to a vec4
    vec4 uLayerRot[16];   // radians
    vec4 uLayerDepth[16]; // metres of relief seen as volume near the camera, 0 = flat
} terrainMat;

layout(set = 2, binding = 0) uniform sampler2D uSplatMap;
layout(set = 2, binding = 1) uniform sampler2D uLayer0;
layout(set = 2, binding = 2) uniform sampler2D uLayer1;
layout(set = 2, binding = 3) uniform sampler2D uLayer2;
layout(set = 2, binding = 4) uniform sampler2D uLayer3;
layout(set = 2, binding = 5) uniform sampler2D uNormalMap;
layout(set = 2, binding = 6) uniform sampler2D uShadowMap0;
layout(set = 2, binding = 7) uniform sampler2D uShadowMap1;
layout(set = 2, binding = 8) uniform samplerCube uPointShadow0;
layout(set = 2, binding = 9) uniform samplerCube uPointShadow1;
layout(set = 2, binding = 10) uniform sampler2D uSpotShadow0;
layout(set = 2, binding = 11) uniform sampler2D uSpotShadow1;
// Layered painting: four layers a texel (indices and weights, read without filtering) over one array slice per layer.
layout(set = 2, binding = 12) uniform sampler2D uLayerIndex;
layout(set = 2, binding = 13) uniform sampler2D uLayerWeight;
layout(set = 2, binding = 14) uniform sampler2DArray uLayerArray;
layout(set = 2, binding = 15) uniform sampler2DArray uReliefArray;  // normal in rgb, height in alpha

layout(location = 0) out vec4 outColor;
// Photon G-buffer (see GpuSceneRenderer.hpp for the fixed attachment order).
layout(location = 1) out vec4 gAlbedo;
layout(location = 2) out vec4 gNormalMaterial;
layout(location = 3) out vec4 gDirect;

vec2 octEncode(vec3 n) {
    n /= max(abs(n.x) + abs(n.y) + abs(n.z), 1e-6);
    vec2 e = n.xy;
    if (n.z < 0.0) {
        e = (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    }
    return e * 0.5 + 0.5;
}

const vec2 kShadowPoisson[12] = vec2[](
    vec2(-0.326, -0.406), vec2(-0.840, -0.074), vec2(-0.696, 0.457), vec2(-0.203, 0.621),
    vec2(0.962, -0.195), vec2(0.473, -0.480), vec2(0.519, 0.767), vec2(0.185, -0.893),
    vec2(0.507, 0.064), vec2(0.896, 0.412), vec2(-0.322, -0.933), vec2(-0.792, -0.598));

// Normal-offset, texel-scaled bias and a rotated Poisson PCF (TAA averages the rotation).
float sampleShadowMapAtlas(sampler2D shadowMap, mat4 lightVP, vec3 worldPos, vec3 normal,
                           int cascade, int cascadeCount) {
    vec2 atlasSize = vec2(textureSize(shadowMap, 0));
    float res = cascadeCount > 1 ? atlasSize.x * 0.5 : atlasSize.x;
    float scaleX = length(vec3(lightVP[0][0], lightVP[1][0], lightVP[2][0]));
    float depthPerMeter = length(vec3(lightVP[0][2], lightVP[1][2], lightVP[2][2]));
    vec4 probe = lightVP * vec4(worldPos, 1.0);
    if (probe.w <= 1e-5) return 1.0;
    float texelWorld = 2.0 * probe.w / max(scaleX * res, 1e-5);

    vec3 lightAxis = normalize(vec3(lightVP[0][2], lightVP[1][2], lightVP[2][2]));
    float NoL = abs(dot(normal, lightAxis));
    vec3 offsetPos = worldPos + normal * texelWorld * (0.6 + 1.6 * (1.0 - NoL));

    vec4 clip = lightVP * vec4(offsetPos, 1.0);
    if (clip.w <= 1e-5) return 1.0;
    vec3 ndc = clip.xyz / clip.w;
    if (abs(ndc.x) > 1.0 || abs(ndc.y) > 1.0 || ndc.z < 0.0 || ndc.z > 1.0) return 1.0;

    vec2 uv = vec2(ndc.x * 0.5 + 0.5, 1.0 - (ndc.y * 0.5 + 0.5));
    vec2 tileMin = vec2(0.0);
    vec2 tileMax = vec2(1.0);
    if (cascadeCount > 1) {
        vec2 offset = vec2(float(cascade % 2) * 0.5, float(cascade / 2) * 0.5);
        uv = uv * 0.5 + offset;
        tileMin = offset;
        tileMax = offset + 0.5;
    }
    vec2 texel = 1.0 / atlasSize;
    tileMin += texel;
    tileMax -= texel;

    float bias = depthPerMeter * texelWorld * 0.75 / max(probe.w, 1e-5) + 0.0004;
    float depth = ndc.z - bias;
    float angle = 6.2831853 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    mat2 rot = mat2(cos(angle), sin(angle), -sin(angle), cos(angle));
    float lit = 0.0;
    for (int i = 0; i < 12; ++i) {
        vec2 o = rot * kShadowPoisson[i] * texel * 1.75;
        float stored = textureLod(shadowMap, clamp(uv + o, tileMin, tileMax), 0.0).r;
        lit += depth > stored ? 0.0 : 1.0;
    }
    return lit / 12.0;
}

int selectDirCascade(float viewDepth, vec4 splitData) {
    int count = int(splitData.w);
    if (count <= 1) return 0;
    if (viewDepth < splitData.x) return 0;
    if (viewDepth < splitData.y) return 1;
    if (viewDepth < splitData.z) return 2;
    return 3;
}

float sampleDirShadow(sampler2D shadowMap, int lightIndex, vec3 worldPos, vec3 normal) {
    vec4 splitData = shadows.uDirCascadeSplits[lightIndex];
    float viewDepth = (shadows.uCameraView * vec4(worldPos, 1.0)).z;
    if (viewDepth < 0.0) viewDepth = -viewDepth;
    int cascade = selectDirCascade(viewDepth, splitData);
    mat4 lightVP = shadows.uDirShadowVP[lightIndex * 4 + cascade];
    return sampleShadowMapAtlas(shadowMap, lightVP, worldPos, normal, cascade, int(splitData.w));
}

float sampleSpotShadow(sampler2D shadowMap, mat4 lightVP, vec3 worldPos, vec3 normal) {
    return sampleShadowMapAtlas(shadowMap, lightVP, worldPos, normal, 0, 1);
}

float samplePointShadow(samplerCube shadowCube, vec3 worldPos, vec3 lightPos, float radius) {
    vec3 toFrag = worldPos - lightPos;
    float dist = length(toFrag);
    if (dist > radius) return 1.0;
    float stored = texture(shadowCube, toFrag).r;
    return (dist - 0.05 > stored) ? 0.0 : 1.0;
}

// How much each of the three projections shows. Steep weights: on a slope one picture is seen, not two over each other.
vec3 projectionWeights(vec3 n) {
    vec3 w = max(abs(normalize(n)), vec3(0.0001));
    w *= w;
    w *= w;
    w *= w;
    return w / (w.x + w.y + w.z);
}

vec3 triplanarSample(sampler2D tex, vec3 localPos, vec3 blend, float tileScale) {
    vec3 scaled = localPos / max(tileScale, 0.1);
    vec3 xProj = texture(tex, scaled.yz).rgb;
    vec3 yProj = texture(tex, scaled.xz).rgb;
    vec3 zProj = texture(tex, scaled.xy).rgb;
    return xProj * blend.x + yProj * blend.y + zProj * blend.z;
}

// What the painted layers make of a point of the ground.
struct Ground {
    vec3 albedo;
    vec3 slope;    // what the relief adds to the normal, in terrain space
    float height;  // 0..1 within the relief
    float roughness;
};

// How the point of the ground moves from one pixel to the next, in terrain space. Taken once, before any point is moved
// along the relief: there the step between two pixels says nothing about the size of either.
vec3 g_localDx = vec3(0.0);
vec3 g_localDy = vec3(0.0);

mat2 layerTurn(int slice) {
    float a = terrainMat.uLayerRot[slice >> 2][slice & 3];
    return mat2(cos(a), sin(a), -sin(a), cos(a));
}

vec4 readLayer(sampler2DArray maps, int slice, vec2 at, vec2 dx, vec2 dy) {
    return textureGrad(maps, vec3(at, float(slice)), dx, dy);
}

vec3 projectLayer(int slice, vec3 scaled, float scale, mat2 turn, vec3 blend) {
    vec3 dx = g_localDx * scale;
    vec3 dy = g_localDy * scale;
    return readLayer(uLayerArray, slice, turn * scaled.yz, turn * dx.yz, turn * dy.yz).rgb * blend.x +
           readLayer(uLayerArray, slice, turn * scaled.xz, turn * dx.xz, turn * dy.xz).rgb * blend.y +
           readLayer(uLayerArray, slice, turn * scaled.xy, turn * dx.xy, turn * dy.xy).rgb * blend.z;
}

float layerScale(int slice) {
    return 1.0 / max(terrainMat.uLayerTile[slice >> 2][slice & 3], 0.1);
}

vec3 triplanarLayer(int slice, vec3 localPos, vec3 blend) {
    float scale = layerScale(slice);
    vec3 scaled = localPos * scale;
    mat2 turn = layerTurn(slice);
    vec3 fine = projectLayer(slice, scaled, scale, turn, blend);
    // From afar the repeats of one picture line up into a grid: a larger, turned copy of it breaks them up.
    const mat2 kAside = mat2(0.8, 0.6, -0.6, 0.8);
    vec3 broad = projectLayer(slice, scaled * 0.23, scale * 0.23, kAside * turn, blend);
    float away = smoothstep(10.0, 45.0, length(lights.uCameraPos.xyz - v_worldPos));
    return mix(fine, broad, 0.55 * away);
}

// The relief of a layer: xyz the slope it adds, w its height. A picture without an alpha channel has no height. The blue
// channel is the roughness: a plain normal map has its z there, close to 1, which is a matt ground.
vec4 triplanarRelief(int slice, vec3 localPos, vec3 blend, out float roughness) {
    float scale = layerScale(slice);
    vec3 scaled = localPos * scale;
    vec3 dx = g_localDx * scale;
    vec3 dy = g_localDy * scale;
    mat2 turn = layerTurn(slice);
    vec4 px = readLayer(uReliefArray, slice, turn * scaled.yz, turn * dx.yz, turn * dy.yz);
    vec4 py = readLayer(uReliefArray, slice, turn * scaled.xz, turn * dx.xz, turn * dy.xz);
    vec4 pz = readLayer(uReliefArray, slice, turn * scaled.xy, turn * dx.xy, turn * dy.xy);
    // Slopes turn back with the picture.
    vec2 gx = (px.xy * 2.0 - 1.0) * turn;
    vec2 gy = (py.xy * 2.0 - 1.0) * turn;
    vec2 gz = (pz.xy * 2.0 - 1.0) * turn;
    vec3 slope = vec3(0.0, gx) * blend.x + vec3(gy.x, 0.0, gy.y) * blend.y + vec3(gz, 0.0) * blend.z;
    float h = px.a * blend.x + py.a * blend.y + pz.a * blend.z;
    roughness = px.b * blend.x + py.b * blend.y + pz.b * blend.z;
    return vec4(slope, h > 0.999 ? 0.5 : h);
}

// Which layers are painted at a point, and how much of each.
struct Painted {
    vec4 slice;
    vec4 weight;
};

// The four layers of the nearest texel are blended by their
// weights, smoothed over the four texels around the point so a painted edge is not a staircase of squares.
Painted paintedLayers(vec3 local) {
    float halfX = terrainMat.uWorldSize.x * 0.5;
    float halfZ = terrainMat.uWorldSize.y * 0.5;
    vec2 uv = vec2(clamp((local.x + halfX) / max(terrainMat.uWorldSize.x, 0.0001), 0.0, 1.0),
                   clamp((local.z + halfZ) / max(terrainMat.uWorldSize.y, 0.0001), 0.0, 1.0));
    vec2 size = vec2(textureSize(uLayerIndex, 0));
    vec2 texel = 1.0 / size;
    vec2 p = uv * size - 0.5;
    vec2 f = fract(p);
    vec2 base = (floor(p) + 0.5) * texel;
    vec4 own = floor(texture(uLayerIndex, uv) * 255.0 + 0.5);

    vec4 acc = vec4(0.0);
    for (int corner = 0; corner < 4; ++corner) {
        vec2 off = vec2(float(corner & 1), float(corner >> 1));
        vec2 pos = base + off * texel;
        float bw = (off.x > 0.5 ? f.x : 1.0 - f.x) * (off.y > 0.5 ? f.y : 1.0 - f.y);
        vec4 ci = floor(texture(uLayerIndex, pos) * 255.0 + 0.5);
        vec4 cw = texture(uLayerWeight, pos);
        for (int k = 0; k < 4; ++k) {
            vec4 same = vec4(equal(ci, vec4(own[k])));
            acc[k] += bw * dot(same, cw);
        }
    }
    float total = acc.x + acc.y + acc.z + acc.w;
    return Painted(own, total < 1e-4 ? vec4(1.0, 0.0, 0.0, 0.0) : acc / total);
}

// ---- Volume of the relief (parallax occlusion). The ground is a surface with the relief hanging below it, as deep as
// each layer says; the ray from the eye goes on through it until it meets a height. What stands up hides what lies behind.
const int kVolumeSteps = 28;
const float kVolumeNear = 9.0;   // metres from the camera with all of it
const float kVolumeFar = 18.0;   // and with none

struct Volume {
    vec4 slice;
    vec4 depth;   // metres of each painted layer here
    vec4 lod;
    vec3 blend;
    float deepest;
};

Volume volumeAt(vec3 local, vec3 blend) {
    Volume vol = Volume(vec4(0.0), vec4(0.0), vec4(0.0), blend, 0.0);
    float share = 1.0 - smoothstep(kVolumeNear, kVolumeFar, length(lights.uCameraPos.xyz - v_worldPos));
    if (terrainMat.uFlags.w < 0.5 || share <= 0.0) return vol;
    Painted painted = paintedLayers(local);
    vol.slice = painted.slice;
    // One sharpness for the whole ray, between the long and the short side of the pixel on the ground.
    float footprint = sqrt(max(length(g_localDx) * length(g_localDy), 1e-12));
    float texels = float(textureSize(uReliefArray, 0).x);
    for (int k = 0; k < 4; ++k) {
        int slice = int(painted.slice[k]);
        vol.depth[k] = painted.weight[k] * terrainMat.uLayerDepth[slice >> 2][slice & 3] * share;
        vol.lod[k] = max(log2(footprint * layerScale(slice) * texels), 0.0);
    }
    vol.deepest = dot(vol.depth, vec4(1.0));
    return vol;
}

// Metres the relief lies below the surface at a point.
float reliefBelow(Volume vol, vec3 local) {
    float below = 0.0;
    for (int k = 0; k < 4; ++k) {
        if (vol.depth[k] <= 0.0005) continue;
        int slice = int(vol.slice[k]);
        vec3 scaled = local * layerScale(slice);
        mat2 turn = layerTurn(slice);
        float s = vol.slice[k];
        float h = 0.0;
        if (vol.blend.x > 0.02) h += textureLod(uReliefArray, vec3(turn * scaled.yz, s), vol.lod[k]).a * vol.blend.x;
        if (vol.blend.y > 0.02) h += textureLod(uReliefArray, vec3(turn * scaled.xz, s), vol.lod[k]).a * vol.blend.y;
        if (vol.blend.z > 0.02) h += textureLod(uReliefArray, vec3(turn * scaled.xy, s), vol.lod[k]).a * vol.blend.z;
        below += vol.depth[k] * (1.0 - min(h, 1.0));
    }
    return below;
}

// Where the ray from the eye meets the relief; `below` is how deep that is. `toEye` and `up` are in terrain space.
vec3 marchRelief(Volume vol, vec3 local, vec3 toEye, vec3 up, out float below) {
    // At the lowest angles the ray would run on for metres: it is held to a length the steps can cover.
    vec3 path = -toEye / max(dot(toEye, up), 0.12);
    float stride = vol.deepest / float(kVolumeSteps);
    float at = 0.0;
    float ground = reliefBelow(vol, local);
    float lastAt = 0.0;
    float lastGround = ground;
    for (int i = 0; i < kVolumeSteps && at < ground; ++i) {
        lastAt = at;
        lastGround = ground;
        at += stride;
        ground = reliefBelow(vol, local + path * at);
    }
    float over = at - ground;
    float under = lastGround - lastAt;
    below = mix(lastAt, at, under / max(over + under, 1e-5));
    return local + path * below;
}

// How much of the sun reaches a point of the relief past what stands around it.
float reliefSunlight(Volume vol, vec3 local, float below, vec3 toSun, vec3 up) {
    const int kSteps = 8;
    vec3 path = toSun / max(dot(toSun, up), 0.2);
    float blocked = 0.0;
    for (int i = 1; i <= kSteps; ++i) {
        float climbed = below * float(i) / float(kSteps + 1);
        blocked = max(blocked, (below - climbed) - reliefBelow(vol, local + path * climbed));
    }
    return 1.0 - 0.85 * smoothstep(0.0, 0.12 * vol.deepest, blocked);
}

// The painted layers at a point of the terrain.
Ground sampleLayers(vec3 local, vec3 blend) {
    Painted painted = paintedLayers(local);
    vec4 own = painted.slice;
    vec4 acc = painted.weight;
    Ground ground = Ground(vec3(0.0), vec3(0.0), 0.5, 1.0);
    vec4 relief[4];
    float rough[4];
    if (terrainMat.uFlags.w > 0.5) {
        // Where two layers meet, the higher one of each spot shows: leaves lie between stones instead of fading into them.
        const float kSoft = 0.2;
        vec4 level = vec4(-1.0);
        for (int k = 0; k < 4; ++k) {
            if (acc[k] <= 0.0) continue;
            relief[k] = triplanarRelief(int(own[k]), local, blend, rough[k]);
            level[k] = acc[k] + relief[k].w * min(acc[k] * 4.0, 1.0);
        }
        float top = max(max(level.x, level.y), max(level.z, level.w));
        acc = max(level - (top - kSoft), vec4(0.0));
        acc /= acc.x + acc.y + acc.z + acc.w;
        ground.height = 0.0;
        ground.roughness = 0.0;
        for (int k = 0; k < 4; ++k) {
            if (acc[k] <= 0.0) continue;
            ground.slope += relief[k].xyz * acc[k];
            ground.height += relief[k].w * acc[k];
            ground.roughness += rough[k] * acc[k];
        }
    }
    for (int k = 0; k < 4; ++k) {
        if (acc[k] > 0.0) ground.albedo += triplanarLayer(int(own[k]), local, blend) * acc[k];
    }
    return ground;
}

vec3 applyDetailVariation(vec3 albedo, vec3 localPos) {
    float macro = sin(localPos.x * 0.08) * sin(localPos.z * 0.06) * 0.015;
    return clamp(albedo * (1.0 + macro), 0.0, 1.0);
}

vec3 sampleTerrainAlbedo(vec3 n) {
    const float tileScale = max(terrainMat.uWorldSize.z, 0.1);
    vec3 blend = projectionWeights(n);
    vec3 local = (terrainMat.uModelInv * vec4(v_worldPos, 1.0)).xyz;

    if (terrainMat.uFlags.x > 0.5) {
        float halfX = terrainMat.uWorldSize.x * 0.5;
        float halfZ = terrainMat.uWorldSize.y * 0.5;
        float su = clamp((local.x + halfX) / max(terrainMat.uWorldSize.x, 0.0001), 0.0, 1.0);
        float sv = clamp((local.z + halfZ) / max(terrainMat.uWorldSize.y, 0.0001), 0.0, 1.0);
        vec4 weights = texture(uSplatMap, vec2(su, sv));
        vec3 albedo = vec3(0.0);
        albedo += triplanarSample(uLayer0, local, blend, tileScale) * weights.r;
        albedo += triplanarSample(uLayer1, local, blend, tileScale) * weights.g;
        albedo += triplanarSample(uLayer2, local, blend, tileScale) * weights.b;
        albedo += triplanarSample(uLayer3, local, blend, tileScale) * weights.a;
        if (dot(albedo, vec3(1.0)) > 1e-4) {
            return applyDetailVariation(albedo, local);
        }
    }
    return applyDetailVariation(triplanarSample(uLayer3, local, blend, tileScale), local);
}

vec3 sampleTerrainNormal(vec3 n) {
    if (lights.uFlags.y < 0.5) return normalize(n);
    const float tileScale = max(terrainMat.uWorldSize.z, 0.1);
    vec3 blend = projectionWeights(n);
    vec3 local = (terrainMat.uModelInv * vec4(v_worldPos, 1.0)).xyz;
    vec3 map = triplanarSample(uNormalMap, local, blend, tileScale) * 2.0 - 1.0;
    vec3 T = normalize(v_tangent);
    vec3 B = normalize(v_bitangent);
    mat3 tbn = mat3(T, B, normalize(n));
    return normalize(tbn * map);
}

// ---- Cloud shadows: where the sun's ray to this point crosses the cloud layer, how thick is the cloud there. The same
// noise as the sky's clouds (three octaves, no detail: a shadow is soft), read at two heights of the layer.
float csHash(vec3 p) {
    p = fract(p * 0.1031);
    p += dot(p, p.yzx + 33.33);
    return fract((p.x + p.y) * p.z);
}

float csNoise(vec3 p) {
    vec3 i = floor(p);
    vec3 f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(mix(csHash(i), csHash(i + vec3(1, 0, 0)), f.x),
                   mix(csHash(i + vec3(0, 1, 0)), csHash(i + vec3(1, 1, 0)), f.x), f.y),
               mix(mix(csHash(i + vec3(0, 0, 1)), csHash(i + vec3(1, 0, 1)), f.x),
                   mix(csHash(i + vec3(0, 1, 1)), csHash(i + vec3(1, 1, 1)), f.x), f.y),
               f.z);
}

float csFbm(vec3 p) {
    float value = 0.0;
    float amplitude = 0.5;
    for (int i = 0; i < 3; ++i) {
        value += amplitude * csNoise(p);
        p = p * 2.03 + vec3(17.1, 9.2, 13.7);
        amplitude *= 0.5;
    }
    return value / 0.875;
}

float cloudShadow(vec3 world) {
    float strength = lights.uCloudShadowA.x;
    vec3 sun = lights.uCloudShadowC.xyz;
    if (strength <= 0.0 || sun.y <= 0.03) return 1.0;
    float base = lights.uCloudShadowB.w;
    float top = lights.uCloudShadowC.w;
    float span = max(top - base, 1.0);
    float optical = 0.0;
    for (int i = 0; i < 2; ++i) {
        float altitude = base + span * (i == 0 ? 0.32 : 0.68);
        float t = (altitude - world.y) / sun.y;
        if (t <= 0.0) continue;  // the point is above this part of the layer
        vec3 q = (world + sun * t + lights.uCloudShadowB.xyz) * 0.00125;
        float shape = csFbm(q);
        float coverage = lights.uCloudShadowA.y;
        float cover = smoothstep(1.00 - coverage, 1.12 - coverage, shape);
        optical += cover * lights.uCloudShadowA.z * span * 0.5 * 0.008;
    }
    float transmittance = exp(-optical);
    return mix(1.0, transmittance, clamp(strength, 0.0, 1.0));
}

// ---- The sky under trees: what the crowns over a point leave of its light, and in which colour.
layout(std430, set = 2, binding = 16) readonly buffer CanopyCells {
    vec4 cells[];  // share of the sky hidden, height the leaves begin at, height they end at
} canopy;

vec3 skyThroughCrowns(vec3 world) {
    float strength = lights.uCanopyShade.w;
    int side = int(lights.uCanopyMap.w);
    if (strength <= 0.0 || side == 0) return vec3(1.0);
    vec2 at = (world.xz - lights.uCanopyMap.xy) * lights.uCanopyMap.z - 0.5;
    ivec2 first = ivec2(floor(at));
    vec2 f = at - vec2(first);
    vec3 sum = vec3(0.0);
    for (int corner = 0; corner < 4; ++corner) {
        ivec2 off = ivec2(corner & 1, corner >> 1);
        ivec2 p = first + off;
        if (p.x < 0 || p.y < 0 || p.x >= side || p.y >= side) continue;
        float w = (off.x == 1 ? f.x : 1.0 - f.x) * (off.y == 1 ? f.y : 1.0 - f.y);
        vec3 cell = canopy.cells[p.y * side + p.x].xyz;
        sum += w * vec3(cell.x, cell.x * cell.yz);
    }
    if (sum.x <= 0.001) return vec3(1.0);
    vec2 leaves = sum.yz / sum.x;
    // Inside the crowns the light comes back leaf by leaf; over them the sky is open.
    float under = 1.0 - smoothstep(leaves.x, max(leaves.y, leaves.x + 0.1), world.y);
    return mix(vec3(1.0), lights.uCanopyShade.rgb, strength * sum.x * under);
}

// How a point of the ground mirrors light: stone and soil are dielectrics (F0 0.04), the terms are those of scene_lit.
// The part of area light `i` that reaches this point.
float areaVisibility(int i, vec3 normal) {
    int map = int(lights.uAreaCentre[i].w);
    if (lights.uFlags.x < 0.5 || map < 0 || shadows.uSpotShadowValid[map] < 0.5) return 1.0;
    vec3 centre = lights.uAreaCentre[i].xyz;
    vec3 right = lights.uAreaRight[i].xyz;
    vec3 up = lights.uAreaUp[i].xyz;
    return map == 0 ? areaShadow(uSpotShadow0, shadows.uSpotShadowVP[0], v_worldPos, normal, centre, right, up, gl_FragCoord.xy)
                    : areaShadow(uSpotShadow1, shadows.uSpotShadowVP[1], v_worldPos, normal, centre, right, up, gl_FragCoord.xy);
}

float groundSpecular(vec3 n, vec3 v, vec3 l, float roughness) {
    vec3 h = normalize(v + l);
    float NoL = max(dot(n, l), 0.0);
    float NoV = max(dot(n, v), 1e-4);
    float NoH = max(dot(n, h), 0.0);
    float a = max(roughness * roughness, 0.002);
    float a2 = a * a;
    float d = (NoH * a2 - NoH) * NoH + 1.0;
    float D = a2 / max(3.14159265 * d * d, 1e-7);
    float gv = NoL * sqrt(NoV * NoV * (1.0 - a2) + a2);
    float gl = NoV * sqrt(NoL * NoL * (1.0 - a2) + a2);
    float V = 0.5 / max(gv + gl, 1e-5);
    float F = 0.04 + 0.96 * pow(1.0 - max(dot(v, h), 0.0), 5.0);
    return D * V * F;
}

// The share of the sky a rough dielectric sends back (split sum, as in scene_lit).
float groundSkyShare(float roughness, float NoV) {
    vec4 r = roughness * vec4(-1.0, -0.0275, -0.572, 0.022) + vec4(1.0, 0.0425, 1.04, -0.04);
    float a004 = min(r.x * r.x, exp2(-9.28 * NoV)) * r.x + r.y;
    vec2 AB = vec2(-1.04, 1.04) * a004 + r.zw;
    return 0.04 * AB.x + AB.y;
}

void main() {
    // Painted layers bring their own relief. The terrain's one normal map belongs to another ground: over theirs it drew
    // black streaks across soil and leaves.
    bool ownRelief = terrainMat.uFlags.z > 0.5 && terrainMat.uFlags.w > 0.5;
    vec3 n = ownRelief ? normalize(v_normal) : sampleTerrainNormal(v_normal);
    vec3 shadowNormal = normalize(v_normal);
    vec3 surfaceAlbedo;
    float hollow = 1.0;
    float roughness = 1.0;
    Volume volume = Volume(vec4(0.0), vec4(0.0), vec4(0.0), vec3(0.0), 0.0);
    vec3 reliefPoint = vec3(0.0);
    vec3 localUp = vec3(0.0, 1.0, 0.0);
    float sunk = 0.0;
    if (terrainMat.uFlags.z > 0.5) {
        vec3 local = (terrainMat.uModelInv * vec4(v_worldPos, 1.0)).xyz;
        vec3 blend = projectionWeights(n);
        g_localDx = dFdx(local);
        g_localDy = dFdy(local);
        volume = volumeAt(local, blend);
        if (volume.deepest > 0.001) {
            mat3 toLocal = mat3(terrainMat.uModelInv);
            localUp = normalize(transpose(inverse(toLocal)) * normalize(v_normal));
            local = marchRelief(volume, local, normalize(toLocal * (lights.uCameraPos.xyz - v_worldPos)), localUp, sunk);
            reliefPoint = local;
        }
        Ground ground = sampleLayers(local, blend);
        surfaceAlbedo = applyDetailVariation(ground.albedo, local) * lights.uAlbedo.rgb;
        // The relief is in terrain space; its slope leans the ground's own normal.
        n = normalize(n + transpose(mat3(terrainMat.uModelInv)) * ground.slope);
        // Less of the sky reaches the bottom of the relief.
        hollow = mix(0.55, 1.0, smoothstep(0.0, 0.55, ground.height));
        roughness = clamp(ground.roughness, 0.05, 1.0);
    } else {
        surfaceAlbedo = sampleTerrainAlbedo(n) * lights.uAlbedo.rgb;
    }
    // Sky irradiance replaces the flat ambient once IBL is on, matching scene_lit.
    vec3 ambient = lights.uIblParams.y > 0.5 ? lights.uIblColor.rgb * max(lights.uIblParams.x, 0.0)
                                             : lights.uAmbient.rgb;
    ambient *= skyThroughCrowns(v_worldPos);
    vec3 color = ambient * hollow * surfaceAlbedo;
    // A ground without a roughness picture stays matt.
    const bool shines = roughness < 0.99;
    vec3 view = normalize(lights.uCameraPos.xyz - v_worldPos);
    vec3 mirrored = vec3(0.0);
    if (shines) {
        // Seen at a low angle the ground mirrors what stands on the horizon, not open sky: its own bumps, plants, hills.
        float up = max(reflect(-view, normalize(v_normal)).y, 0.0);
        float open = hollow * hollow * smoothstep(0.1, 0.9, up);
        mirrored = ambient * open * groundSkyShare(roughness, max(dot(n, view), 1e-4));
    }
    // The same as every other surface (scene_lit): ground and rock under one sun must match.
    const float kDiffuseScale = 1.0;

    for (int i = 0; i < lights.uDirCount; ++i) {
        vec3 dir = normalize(-lights.uDirData[i].xyz);
        float ndotl = max(dot(n, dir), 0.0);
        vec3 diffuse = lights.uDirColor[i].rgb * lights.uDirData[i].w * ndotl * kDiffuseScale;

        float shadow = i == 0 ? cloudShadow(v_worldPos) : 1.0;
        if (lights.uFlags.x > 0.5) {
            if (i == 0 && shadows.uDirShadowValid.x > 0.5) {
                shadow *= sampleDirShadow(uShadowMap0, 0, v_worldPos, shadowNormal);
            } else if (i == 1 && shadows.uDirShadowValid.y > 0.5) {
                shadow *= sampleDirShadow(uShadowMap1, 1, v_worldPos, shadowNormal);
            }
        }
        if (i == 0 && volume.deepest > 0.001 && ndotl > 0.0) {
            shadow *= reliefSunlight(volume, reliefPoint, sunk, normalize(mat3(terrainMat.uModelInv) * dir), localUp);
        }
        color += diffuse * surfaceAlbedo * shadow;
        if (shines) mirrored += diffuse * groundSpecular(n, view, dir, roughness) * shadow * hollow;
    }

    for (int i = 0; i < lights.uPointCount; ++i) {
        vec3 toLight = lights.uPointData[i].xyz - v_worldPos;
        float dist = length(toLight);
        float radius = max(lights.uPointData[i].w, 0.001);
        if (dist > radius) continue;
        vec3 ldir = toLight / dist;
        float atten = 1.0 - smoothstep(radius * 0.75, radius, dist);
        float ndotl = max(dot(n, ldir), 0.0);
        vec3 diffuse = lights.uPointColor[i].rgb * lights.uPointColor[i].a * ndotl * atten *
                       kDiffuseScale;

        float shadow = 1.0;
        if (lights.uFlags.x > 0.5) {
            if (i == 0 && shadows.uPointShadowValid.x > 0.5) {
                shadow = samplePointShadow(uPointShadow0, v_worldPos,
                    shadows.uPointShadowPos[0].xyz, shadows.uPointShadowRadius.x);
            } else if (i == 1 && shadows.uPointShadowValid.y > 0.5) {
                shadow = samplePointShadow(uPointShadow1, v_worldPos,
                    shadows.uPointShadowPos[1].xyz, shadows.uPointShadowRadius.y);
            }
        }
        color += diffuse * surfaceAlbedo * shadow;
        if (shines) mirrored += diffuse * groundSpecular(n, view, ldir, roughness) * shadow * hollow;
    }

    for (int i = 0; i < lights.uSpotCount; ++i) {
        vec3 toPoint = v_worldPos - lights.uSpotData[i].xyz;
        float dist = length(toPoint);
        float radius = max(lights.uSpotData[i].w, 0.001);
        if (dist > radius) continue;
        vec3 fromLight = toPoint / dist;
        vec3 spotDir = normalize(lights.uSpotDir[i].xyz);
        float cone = dot(spotDir, fromLight);
        float cosHalfAngle = lights.uSpotAngle[i].x;
        if (cone < cosHalfAngle) continue;
        float spotAtten = (cone - cosHalfAngle) / max(0.0001, 1.0 - cosHalfAngle);
        float rangeAtten = 1.0 - (dist / radius);
        vec3 ldir = -fromLight;
        float ndotl = max(dot(n, ldir), 0.0);
        vec3 diffuse = lights.uSpotColor[i].rgb * lights.uSpotDir[i].w * ndotl * spotAtten *
                       rangeAtten * rangeAtten * kDiffuseScale;
        float shadow = 1.0;
        if (lights.uFlags.x > 0.5) {
            int map = int(lights.uSpotAngle[i].y);
            if (map == 0 && shadows.uSpotShadowValid.x > 0.5) {
                shadow = sampleSpotShadow(uSpotShadow0, shadows.uSpotShadowVP[0], v_worldPos, shadowNormal);
            } else if (map == 1 && shadows.uSpotShadowValid.y > 0.5) {
                shadow = sampleSpotShadow(uSpotShadow1, shadows.uSpotShadowVP[1], v_worldPos, shadowNormal);
            }
        }
        color += diffuse * surfaceAlbedo * shadow;
        if (shines) mirrored += diffuse * groundSpecular(n, view, ldir, roughness) * shadow * hollow;
    }

    for (int i = 0; i < int(lights.uAreaCount.x); ++i) {
        vec3 centre = lights.uAreaCentre[i].xyz;
        vec3 right = lights.uAreaRight[i].xyz;
        vec3 up = lights.uAreaUp[i].xyz;
        vec3 seen = areaVector(v_worldPos, centre, right, up);
        float form = areaForm(seen, n);
        if (form <= 1e-5) continue;
        vec3 radiance = lights.uAreaColor[i].rgb * areaVisibility(i, shadowNormal);
        color += radiance * form * surfaceAlbedo;
        if (!shines) continue;
        vec3 to = areaMirrorPoint(v_worldPos, reflect(-view, n), centre, right, up) - v_worldPos;
        vec3 l = normalize(to);
        float facing = max(-dot(l, areaDirection(right, up)), 0.0);
        float solidAngle = 4.0 * length(right) * length(up) * facing / max(dot(to, to), 1e-6);
        mirrored += radiance * min(groundSpecular(n, view, l, roughness) * max(dot(n, l), 0.0) * solidAngle, 1.0) * hollow;
    }

    color += vec3(0.0) * (lights.uReflectVP[0][0] + lights.uExtra.x + lights.uEmission.x);
    // Terrain is a rough dielectric: no metalness, use the layer-blended normal.
    // D_t excludes the ambient/IBL term accumulated at the start.
    gAlbedo = vec4(max(surfaceAlbedo, vec3(0.0)), 1.0);
    gNormalMaterial = vec4(octEncode(n), roughness, 0.0);
    gDirect = vec4(max(color - ambient * surfaceAlbedo, vec3(0.0)), 0.0);  // a: no reflection to trace
    outColor = vec4(max(color + mirrored, vec3(0.0)), 1.0);
}
