#include "terrain/vegetation/CanopyMap.hpp"

#include <algorithm>
#include <cmath>

namespace Caffeine::Terrain {

namespace {

constexpr f32 kMinCellM = 2.0f;

/// The sky over a point is a dome, not a needle: every cell also sees what its neighbours hide. Heights are weighted by the
/// cover they belong to.
void widen(CanopyMap& map) {
    const i32 side = static_cast<i32>(map.side);
    std::vector<CanopyCell> out(map.cells.size());
    for (i32 j = 0; j < side; ++j) {
        for (i32 i = 0; i < side; ++i) {
            f32 weight = 0.0f, cover = 0.0f, base = 0.0f, top = 0.0f;
            for (i32 dj = -1; dj <= 1; ++dj) {
                for (i32 di = -1; di <= 1; ++di) {
                    const f32 w = (di == 0 ? 2.0f : 1.0f) * (dj == 0 ? 2.0f : 1.0f);
                    weight += w;
                    const i32 x = i + di, z = j + dj;
                    if (x < 0 || z < 0 || x >= side || z >= side) continue;
                    const CanopyCell& cell = map.cells[static_cast<usize>(z * side + x)];
                    cover += w * cell.cover;
                    base += w * cell.cover * cell.base;
                    top += w * cell.cover * cell.top;
                }
            }
            if (cover <= 0.0f) continue;
            CanopyCell& cell = out[static_cast<usize>(j * side + i)];
            cell.cover = cover / weight;
            cell.base = base / cover;
            cell.top = top / cover;
        }
    }
    map.cells = std::move(out);
}

}  // namespace

CanopyCell CanopyMap::at(f32 x, f32 z) const {
    const f32 i = std::floor((x - originX) / cell), j = std::floor((z - originZ) / cell);
    if (cells.empty() || i < 0.0f || j < 0.0f || i >= static_cast<f32>(side) || j >= static_cast<f32>(side)) return {};
    return cells[static_cast<usize>(j) * side + static_cast<usize>(i)];
}

CanopyMap buildCanopyMap(const std::vector<CanopyCrown>& crowns) {
    CanopyMap map;
    f32 minX = 1e30f, minZ = 1e30f, maxX = -1e30f, maxZ = -1e30f;
    for (const CanopyCrown& c : crowns) {
        if (c.radius <= 0.0f || c.top <= c.base) continue;
        minX = std::min(minX, c.x - c.radius);
        minZ = std::min(minZ, c.z - c.radius);
        maxX = std::max(maxX, c.x + c.radius);
        maxZ = std::max(maxZ, c.z + c.radius);
    }
    if (maxX < minX) return map;

    // Two empty cells all round: the widening spreads into them and the map ends in open sky.
    const f32 span = std::max(maxX - minX, maxZ - minZ);
    map.cell = std::max(kMinCellM, span / static_cast<f32>(CanopyMap::kMaxSide - 5));
    map.side = std::min(static_cast<u32>(std::ceil(span / map.cell)) + 5u, CanopyMap::kMaxSide);
    map.originX = minX - 2.0f * map.cell;
    map.originZ = minZ - 2.0f * map.cell;
    map.cells.assign(static_cast<usize>(map.side) * map.side, {});

    std::vector<f32> weight(map.cells.size(), 0.0f);
    for (const CanopyCrown& c : crowns) {
        if (c.radius <= 0.0f || c.top <= c.base) continue;
        // A crown narrower than a cell still hides its share of it.
        const f32 reach = std::max(c.radius, map.cell * 0.75f);
        const f32 share = std::min(1.0f, (c.radius * c.radius) / (reach * reach));
        const auto first = [&](f32 v, f32 origin) { return std::max(0, static_cast<i32>(std::floor((v - reach - origin) / map.cell))); };
        const auto last = [&](f32 v, f32 origin) {
            return std::min(static_cast<i32>(map.side) - 1, static_cast<i32>(std::floor((v + reach - origin) / map.cell)));
        };
        for (i32 j = first(c.z, map.originZ); j <= last(c.z, map.originZ); ++j) {
            for (i32 i = first(c.x, map.originX); i <= last(c.x, map.originX); ++i) {
                const f32 dx = map.originX + (static_cast<f32>(i) + 0.5f) * map.cell - c.x;
                const f32 dz = map.originZ + (static_cast<f32>(j) + 0.5f) * map.cell - c.z;
                const f32 inside = 1.0f - (dx * dx + dz * dz) / (reach * reach);
                if (inside <= 0.0f) continue;
                const f32 hides = CanopyMap::kCrownOpacity * share * std::sqrt(inside);
                const usize at = static_cast<usize>(j) * map.side + static_cast<usize>(i);
                CanopyCell& cell = map.cells[at];
                cell.cover = 1.0f - (1.0f - cell.cover) * (1.0f - hides);
                cell.base += hides * c.base;
                cell.top += hides * c.top;
                weight[at] += hides;
            }
        }
    }
    for (usize i = 0; i < map.cells.size(); ++i) {
        if (weight[i] <= 0.0f) continue;
        map.cells[i].base /= weight[i];
        map.cells[i].top /= weight[i];
    }
    widen(map);
    return map;
}

}  // namespace Caffeine::Terrain
