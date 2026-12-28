// The far field: radiance that reaches P from direction omega, read from the probe levels. Shared by the cascades;
// expects their uniforms (`pc`), `uProbeRadiance`, `uProbeMoments` and octEncode.

/// The world normal of the surface that asks: a probe behind it sees the other side of the wall. Set by main().
vec3 gFarNormal = vec3(0.0);

/// One far-field level: trilinear probes with Chebyshev visibility.
/// `known` is false where the level has nothing to say: outside it, or every probe around P sits in a solid.
vec4 farQueryLevel(int level, vec3 P, vec3 omega, out bool known) {
    const int n = 16;
    const float tile = 10.0;
    const vec3 origin = pc.uFarLevels[level].xyz;
    const float spacing = pc.uFarLevels[level].w;
    const vec2 atlasSize = vec2(pc.uFarParams.x, pc.uFarParams.y);
    const float atlasOffset = float(level) * 160.0;

    known = false;
    vec3 rel = P - origin;
    if (rel.x < 0.0 || rel.y < 0.0 || rel.z < 0.0 ||
        rel.x > 16.0 * spacing || rel.y > 16.0 * spacing || rel.z > 16.0 * spacing) {
        return vec4(pc.uSky.rgb, 1.0);
    }

    vec3 g = rel / spacing - 0.5;
    ivec3 base = ivec3(floor(g));
    vec3 f = g - vec3(base);

    vec3 accum = vec3(0.0);
    float accumV = 0.0;
    float weightSum = 0.0;
    for (int c = 0; c < 8; ++c) {
        ivec3 off = ivec3(c & 1, (c >> 1) & 1, (c >> 2) & 1);
        ivec3 q = clamp(base + off, ivec3(0), ivec3(n - 1));
        float w = (off.x != 0 ? f.x : 1.0 - f.x) *
                  (off.y != 0 ? f.y : 1.0 - f.y) *
                  (off.z != 0 ? f.z : 1.0 - f.z);
        vec3 Q = origin + (vec3(q) + 0.5) * spacing;
        vec3 toP = P - Q;
        float dist = length(toP);
        vec2 eRad = octEncode(omega);
        vec2 eMom = octEncode(dist > 1e-4 ? toP / dist : omega);
        vec2 baseUv = vec2(atlasOffset + float(q.x) * tile, float(q.y + q.z * n) * tile);
        vec2 radUv = (baseUv + vec2(0.5 + clamp(eRad.x, 0.0, 1.0) * 8.0,
                                    0.5 + clamp(eRad.y, 0.0, 1.0) * 8.0)) / atlasSize;
        vec2 momUv = (baseUv + vec2(0.5 + clamp(eMom.x, 0.0, 1.0) * 8.0,
                                    0.5 + clamp(eMom.y, 0.0, 1.0) * 8.0)) / atlasSize;
        vec4 rad = textureLod(uProbeRadiance, radUv, 0.0);
        vec4 mom = textureLod(uProbeMoments, momUv, 0.0);
        if (mom.z < 0.5) continue;  // invalid probe (inside a solid)
        // A probe knows distances to about a tenth of the spacing: 64 directions, and voxels a quarter of it wide.
        float blur = 0.1 * spacing;
        float variance = max(mom.y - mom.x * mom.x, blur * blur);
        float slack = max(dist - mom.x - blur, 0.0);
        float cheb = variance / (variance + slack * slack);
        float side = dot(-toP / max(dist, 1e-4), gFarNormal);
        if (dot(gFarNormal, gFarNormal) > 0.5) w *= max(smoothstep(-0.2, 0.2, side), 1e-3);
        // Never quite zero: where every probe sees P badly the best of them speaks, not the open sky.
        w = max(w, 1e-6) * max(cheb * cheb * cheb, 1e-5);
        accum += w * rad.rgb;
        accumV += w * rad.a;
        weightSum += w;
    }
    if (weightSum <= 0.0) return vec4(pc.uSky.rgb, 1.0);
    known = true;
    return vec4(accum / weightSum, accumV / weightSum);
}

/// Smallest containing level; the outer 25% blends into level+1 (§8.6).
vec4 farQuery(vec3 P, vec3 omega) {
    if (pc.uFarParams.z < 0.5) return vec4(pc.uSky.rgb, 1.0);
    int chosen = -1;
    float blend = 0.0;
    for (int l = 0; l < 4; ++l) {
        vec3 origin = pc.uFarLevels[l].xyz;
        float spacing = pc.uFarLevels[l].w;
        vec3 lo = origin + spacing * 0.5;
        vec3 hi = origin + spacing * 14.5;
        if (P.x < lo.x || P.y < lo.y || P.z < lo.z ||
            P.x > hi.x || P.y > hi.y || P.z > hi.z) {
            continue;
        }
        chosen = l;
        vec3 size = max(hi - lo, vec3(1e-4));
        vec3 local = (P - lo) / size;
        float edge = min(min(local.x, 1.0 - local.x),
                         min(min(local.y, 1.0 - local.y),
                             min(local.z, 1.0 - local.z)));
        blend = (l < 3) ? 1.0 - smoothstep(0.0, 0.25, edge) : 0.0;
        break;
    }
    if (chosen < 0) return vec4(pc.uSky.rgb, 1.0);

    bool known;
    vec4 fine = farQueryLevel(chosen, P, omega, known);
    for (int l = chosen + 1; l < 4 && !known; ++l) {
        fine = farQueryLevel(l, P, omega, known);
        blend = 0.0;
    }
    if (blend > 1e-3 && chosen < 3) {
        vec4 coarse = farQueryLevel(chosen + 1, P, omega, known);
        return known ? mix(fine, coarse, blend) : fine;
    }
    return fine;
}
