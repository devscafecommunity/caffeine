#version 450

// Reflections, first pass, at half resolution: every ray looks for its hit on the screen, and where the screen does not
// know it goes on through Photon's voxels, four clipmap levels of the whole scene. Only a ray that leaves them sees the
// sky. The rays of 4 x 4 texels are one set; post_reflect_apply.frag averages them.

layout(location = 0) in vec2 v_uv;
layout(location = 0) out vec4 outColor;  // rgb radiance, a how much of it the screen gave

layout(set = 2, binding = 0) uniform sampler2D uScene;   // lit, with the bounced light
layout(set = 2, binding = 1) uniform sampler2D uDepth;
layout(set = 2, binding = 2) uniform sampler2D uNormalMaterial;
layout(set = 2, binding = 3) uniform sampler2D uWeight;  // a: share of the picture that is reflection
layout(set = 2, binding = 4) uniform sampler2D uVoxel;
layout(set = 2, binding = 5) uniform sampler2D uRadX;
layout(set = 2, binding = 6) uniform sampler2D uRadY;
layout(set = 2, binding = 7) uniform sampler2D uRadZ;
layout(set = 2, binding = 8) uniform sampler2D uEnvironment;

layout(std140, set = 3, binding = 0) uniform ReflectUBO {
    mat4 uViewProj;
    mat4 uInvViewProj;
    vec4 uCamera;     // xyz, w smallest weight worth a ray
    vec4 uProj;       // x P22, y P23, z longest screen ray (metres)
    vec4 uLevels[4];  // xyz origin, w cell size
    vec4 uSky;        // rgb when there is no environment, w its exposure (0 = none)
    vec4 uSkyLod;     // x last level of the environment
} rf;

const int kCells = 64;
const int kScreenSteps = 32;
const int kVoxelSteps = 160;

vec3 octDecode(vec2 e) {
    e = e * 2.0 - 1.0;
    vec3 n = vec3(e, 1.0 - abs(e.x) - abs(e.y));
    if (n.z < 0.0) n.xy = (1.0 - abs(n.yx)) * vec2(n.x >= 0.0 ? 1.0 : -1.0, n.y >= 0.0 ? 1.0 : -1.0);
    return normalize(n);
}

float viewDistance(float depth) { return rf.uProj.y / (depth + rf.uProj.x); }

vec3 worldAt(vec2 uv, float depth) {
    vec4 p = rf.uInvViewProj * vec4(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, depth, 1.0);
    return p.xyz / p.w;
}

bool screenAt(vec3 p, out vec2 uv, out float dist) {
    vec4 clip = rf.uViewProj * vec4(p, 1.0);
    dist = clip.w;
    if (clip.w <= 0.01) return false;
    uv = vec2(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5);
    return all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)));
}

float behind(vec3 p, out vec2 uv, out bool inside) {
    float dist;
    inside = screenAt(p, uv, dist);
    return inside ? dist - viewDistance(textureLod(uDepth, uv, 0.0).r) : -1.0;
}

vec4 traceScreen(vec3 origin, vec3 dir, float jitter) {
    float before = 0.0;
    for (int i = 0; i < kScreenSteps; ++i) {
        float s = (float(i) + jitter) / float(kScreenSteps);
        float t = rf.uProj.z * s * s + 0.02;
        vec2 uv;
        bool inside;
        float diff = behind(origin + dir * t, uv, inside);
        if (!inside) break;
        if (diff > 0.0 && diff < max(0.15, (t - before) * 1.5)) {
            float lo = before;
            float hi = t;
            for (int k = 0; k < 6; ++k) {
                float mid = 0.5 * (lo + hi);
                if (behind(origin + dir * mid, uv, inside) > 0.0) hi = mid; else lo = mid;
            }
            diff = behind(origin + dir * hi, uv, inside);
            // Still deep behind what is there: the ray passed behind an edge and hit nothing the screen knows.
            if (!inside || diff > 0.1 + 0.02 * hi) break;
            // Seen from behind, the surface is another one.
            if (dot(octDecode(textureLod(uNormalMaterial, uv, 0.0).rg), dir) > 0.1) break;
            vec2 edge = min(uv, 1.0 - uv);
            float sure = smoothstep(0.0, 0.08, min(edge.x, edge.y)) * (1.0 - smoothstep(0.7, 1.0, hi / rf.uProj.z));
            return vec4(textureLod(uScene, uv, 0.0).rgb, sure);
        }
        before = t;
    }
    return vec4(0.0);
}

ivec2 voxelTexel(ivec3 v, int level) { return ivec2(level * 512 + (v.z % 8) * kCells + v.x, (v.z / 8) * kCells + v.y); }

vec3 voxelRadiance(ivec3 v, int level, vec3 dir) {
    ivec2 t = voxelTexel(v, level);
    ivec2 at = ivec2(level * 1024 + 2 * (t.x - level * 512), t.y);
    vec3 x = texelFetch(uRadX, at + ivec2(dir.x > 0.0 ? 1 : 0, 0), 0).rgb;
    vec3 y = texelFetch(uRadY, at + ivec2(dir.y > 0.0 ? 1 : 0, 0), 0).rgb;
    vec3 z = texelFetch(uRadZ, at + ivec2(dir.z > 0.0 ? 1 : 0, 0), 0).rgb;
    return x * (dir.x * dir.x) + y * (dir.y * dir.y) + z * (dir.z * dir.z);
}

bool insideLevel(vec3 p, int level) {
    vec3 at = (p - rf.uLevels[level].xyz) / rf.uLevels[level].w;
    return all(greaterThanEqual(at, vec3(0.0))) && all(lessThan(at, vec3(float(kCells))));
}

vec3 skyLight(vec3 dir, float roughness) {
    if (rf.uSky.w <= 0.0) return rf.uSky.rgb;
    vec2 uv = vec2(atan(dir.x, dir.z) / 6.28318530 + 0.5, 0.5 - asin(clamp(dir.y, -1.0, 1.0)) / 3.14159265);
    float lod = sqrt(roughness) * rf.uSkyLod.x;
    float halfRow = 0.5 / float(max(textureSize(uEnvironment, int(ceil(lod))).y, 1));
    return textureLod(uEnvironment, vec2(uv.x, clamp(uv.y, halfRow, 1.0 - halfRow)), lod).rgb * rf.uSky.w;
}

vec3 traceVoxels(vec3 origin, vec3 dir, float roughness) {
    vec3 safe = mix(vec3(-1.0), vec3(1.0), greaterThanEqual(dir, vec3(0.0))) * max(abs(dir), vec3(1e-5));
    ivec3 way = ivec3(sign(safe));
    float t = 0.0;
    int budget = kVoxelSteps;
    // The ray starts among the voxels of its own surface: nothing counts until it has been in the open.
    bool open = false;
    for (int level = 0; level < 4; ++level) {
        vec3 start = origin + dir * (t + 1e-3);
        if (!insideLevel(start, level)) continue;
        float cell = rf.uLevels[level].w;
        vec3 at = (start - rf.uLevels[level].xyz) / cell;
        ivec3 v = clamp(ivec3(floor(at)), ivec3(0), ivec3(kCells - 1));
        vec3 delta = abs(cell / safe);
        vec3 next = (vec3(v) + step(vec3(0.0), safe) - at) * cell / safe;
        float walked = 0.0;
        for (; budget > 0; --budget) {
            if (any(lessThan(v, ivec3(0))) || any(greaterThanEqual(v, ivec3(kCells)))) break;
            bool solid = texelFetch(uVoxel, voxelTexel(v, level), 0).a >= 0.5;
            if (solid && (open || t + walked > cell * 4.0)) return voxelRadiance(v, level, dir);
            open = open || !solid;
            int axis = next.x < next.y ? (next.x < next.z ? 0 : 2) : (next.y < next.z ? 1 : 2);
            walked = next[axis];
            next[axis] += delta[axis];
            v[axis] += way[axis];
        }
        t += walked;
    }
    return skyLight(dir, roughness);
}

void main() {
    outColor = vec4(0.0);
    float depth = textureLod(uDepth, v_uv, 0.0).r;
    if (depth >= 0.999999 || textureLod(uWeight, v_uv, 0.0).a < rf.uCamera.w) return;
    vec4 surface = textureLod(uNormalMaterial, v_uv, 0.0);
    vec3 n = octDecode(surface.rg);
    float roughness = surface.b;
    vec3 p = worldAt(v_uv, depth);
    vec3 v = normalize(rf.uCamera.xyz - p);

    ivec2 at = ivec2(gl_FragCoord.xy) & 3;
    int k = (at.x * 4 + at.y) * 7 % 16;
    vec2 u = vec2((float(k) + 0.5) / 16.0, fract(float(k) * 0.61803399 + 0.5));

    // One microfacet of the surface (GGX): the rougher, the further its mirror leans.
    float a2 = pow(max(roughness, 0.02), 4.0);
    float cosine = sqrt((1.0 - u.x) / (1.0 + (a2 - 1.0) * u.x));
    float sine = sqrt(max(1.0 - cosine * cosine, 0.0));
    vec3 tangent = normalize(abs(n.y) < 0.9 ? cross(n, vec3(0.0, 1.0, 0.0)) : cross(n, vec3(1.0, 0.0, 0.0)));
    vec3 bitangent = cross(n, tangent);
    float angle = 6.2831853 * u.y;
    vec3 h = normalize(n * cosine + (tangent * cos(angle) + bitangent * sin(angle)) * sine);
    vec3 dir = reflect(-v, h);
    if (dot(dir, n) < 0.02) dir = normalize(reflect(-v, n) + n * 0.02);

    float footprint = distance(rf.uCamera.xyz, p) * 0.002;
    vec4 screen = traceScreen(p + n * (0.02 + footprint), dir, u.y);
    vec3 light = screen.rgb;
    if (screen.a < 1.0) {
        // Rays of one set start a voxel apart, which rounds the blocks off.
        vec2 spread = (vec2(at) + 0.5) / 4.0 - 0.5;
        float cell = rf.uLevels[0].w;
        vec3 from = p + n * cell * 0.75 + (tangent * spread.x + bitangent * spread.y) * cell;
        light = mix(traceVoxels(from, dir, roughness), light, screen.a);
    }
    outColor = vec4(min(light, vec3(64.0)), screen.a);
}
