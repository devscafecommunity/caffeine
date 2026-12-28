// Rectangular area lights, shared by the surface shaders and Photon's injection.
//
// A light is its centre and two half axes (`right`, `up`, in metres); it shines along cross(up, right). Its colour is the
// radiance of the rectangle, the unit of an emissive material: a lamp and the light in it take the same number.

const float kAreaShadowTan = 3.7320508;  // the shadow map looks 150 degrees wide; same as kAreaShadowAngle (C++)

vec3 areaDirection(vec3 right, vec3 up) { return normalize(cross(up, right)); }

// One edge of the rectangle on the unit sphere, over 2 pi (Heitz et al. 2016, with Hill's fit of the arc cosine).
vec3 areaEdge(vec3 a, vec3 b) {
    float x = dot(a, b);
    float y = abs(x);
    float v = (0.8543985 + (0.4965155 + 0.0145206 * y) * y) / (3.4175940 + (4.1616724 + y) * y);
    float scale = x > 0.0 ? v : 0.5 * inversesqrt(max(1.0 - x * x, 1e-7)) - v;
    return cross(a, b) * scale;
}

// The light seen from P as one vector: it points at the light, and its length is the form factor of a surface facing it.
vec3 areaVector(vec3 P, vec3 centre, vec3 right, vec3 up) {
    vec3 rel = centre - P;
    if (dot(rel, areaDirection(right, up)) >= 0.0) return vec3(0.0);  // behind the light
    vec3 a = normalize(rel - right - up);
    vec3 b = normalize(rel + right - up);
    vec3 c = normalize(rel + right + up);
    vec3 d = normalize(rel - right + up);
    vec3 f = areaEdge(a, b) + areaEdge(b, c) + areaEdge(c, d) + areaEdge(d, a);
    return dot(f, rel) < 0.0 ? -f : f;
}

// The share of a surface's view that the light fills, cosine weighted (0..1), with the part below its horizon cut off.
float areaForm(vec3 f, vec3 n) {
    float l = length(f);
    return max((l * l + dot(f, n)) / (l + 1.0), 0.0);
}

// The point of the light a mirror at P would show, or the nearest one to it.
vec3 areaMirrorPoint(vec3 P, vec3 r, vec3 centre, vec3 right, vec3 up) {
    vec3 dir = areaDirection(right, up);
    float along = dot(r, dir);
    float t = along < -1e-4 ? dot(centre - P, dir) / along : 1e4;
    vec3 rel = P + r * t - centre;
    float x = clamp(dot(rel, right) / max(dot(right, right), 1e-8), -1.0, 1.0);
    float y = clamp(dot(rel, up) / max(dot(up, up), 1e-8), -1.0, 1.0);
    return centre + right * x + up * y;
}

vec2 areaSample(int i, vec2 shift) { return fract(vec2(0.7548777, 0.5698403) * float(i) + shift) * 2.0 - 1.0; }

// How much of the light reaches P: blockers are looked for first, and the further they are from P the softer the edge.
float areaShadow(sampler2D map, mat4 lightVP, vec3 P, vec3 n, vec3 centre, vec3 right, vec3 up, vec2 pixel) {
    vec3 dir = areaDirection(right, up);
    vec2 halfSize = vec2(length(right), length(up));
    vec3 x = right / halfSize.x;
    vec3 y = up / halfSize.y;
    float texel = 2.0 * kAreaShadowTan / float(textureSize(map, 0).x);  // metres, a metre from the light

    vec3 rel = P - centre;
    rel += n * texel * max(dot(rel, dir), 0.0) * 1.5;
    float z = dot(rel, dir);
    if (z <= 0.1) return 1.0;
    vec2 at = vec2(dot(rel, x), dot(rel, y)) / z;
    // Past the edge of the map, what is seen at the edge stands in: a wall beside the light goes on up to its height.
    at = clamp(at, vec2(-kAreaShadowTan * 0.99), vec2(kAreaShadowTan * 0.99));

    // Depth in the map is (a + b z) / z.
    float a = (lightVP * vec4(centre, 1.0)).z;
    float b = (lightVP * vec4(dir, 0.0)).z;
    float plane = dot(rel, n);
    float noise = fract(52.9829189 * fract(dot(pixel, vec2(0.06711056, 0.00583715))));
    vec2 shift = vec2(noise, fract(noise * 7.13 + 0.37));

    float blockers = 0.0;
    float nearness = 0.0;
    vec2 reach = min(halfSize * (1.0 / max(z * 0.3, 0.1) - 1.0 / z), vec2(0.8));
    float lit = 0.0;
    // Enough for a clean edge in one frame: without TAA nothing averages it afterwards.
    const int kSearch = 16;
    const int kFilter = 56;
    for (int i = 0; i < kSearch + kFilter; ++i) {
        if (i == kSearch) {
            if (blockers < 0.5) return 1.0;
            if (blockers > float(kSearch) - 0.5 && 1.0 / z > nearness / blockers * 0.98) return 0.0;
            reach = max(halfSize * max(nearness / blockers - 1.0 / z, 0.0), vec2(texel * 1.5));
        }
        vec2 m = at + areaSample(i, shift) * reach;
        // Where this ray meets the surface itself: a wall that runs along the light must not shade itself.
        float toward = dot(n, dir + x * m.x + y * m.y);
        float surface = plane < 0.0 && toward < -1e-3 ? min(plane / toward, z * 4.0) : z;
        // Half a texel of the map is a long way down a surface seen edge-on: the margin grows with that slope.
        float slope = length(vec2(dot(n, x), dot(n, y))) / max(abs(toward), 0.02);
        surface *= 1.0 - min(texel * (1.5 + 1.5 * slope), 0.5);
        vec2 uv = clamp(vec2(m.x, -m.y) / kAreaShadowTan * 0.5 + 0.5, vec2(0.0), vec2(1.0));
        float stored = a / min(textureLod(map, uv, 0.0).r - b, -1e-6);
        bool blocked = stored < surface - 0.01;
        if (i < kSearch) {
            blockers += blocked ? 1.0 : 0.0;
            nearness += blocked ? 1.0 / max(stored, 0.05) : 0.0;
        } else {
            lit += blocked ? 0.0 : 1.0;
        }
    }
    return lit / float(kFilter);
}
