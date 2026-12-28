#pragma once

// How much of the sky the crowns of a terrain's trees hide, as a coarse map seen from above. A rock under a wood is not lit
// by the whole sky: most of it is leaves. The map is built from the trees that stand there now, so planting or removing
// them changes the light below.

#include "core/Types.hpp"

#include <vector>

namespace Caffeine::Terrain {

/// The foliage of one tree: a column of leaves, metres.
struct CanopyCrown {
    f32 x = 0.0f, z = 0.0f;
    f32 radius = 0.0f;
    f32 base = 0.0f;  ///< height the leaves begin at
    f32 top = 0.0f;   ///< height they end at
};

struct CanopyCell {
    f32 cover = 0.0f;  ///< share of the sky hidden, 0..1
    f32 base = 0.0f;
    f32 top = 0.0f;
    f32 pad = 0.0f;
};
static_assert(sizeof(CanopyCell) == 16, "the shaders read a cell as one vec4");

/// A square map of `side` x `side` cells; cell (i, j) is centred at origin + (i + 0.5, j + 0.5) * cell.
struct CanopyMap {
    f32 originX = 0.0f, originZ = 0.0f;
    f32 cell = 1.0f;
    u32 side = 0;
    std::vector<CanopyCell> cells;

    static constexpr u32 kMaxSide = 128;
    /// Leaves let some light past: what the middle of one crown hides.
    static constexpr f32 kCrownOpacity = 0.75f;

    bool empty() const { return cells.empty(); }
    /// The cell under a point; an empty one outside the map.
    CanopyCell at(f32 x, f32 z) const;
};

/// The map that holds these crowns; empty when there are none.
CanopyMap buildCanopyMap(const std::vector<CanopyCrown>& crowns);

}  // namespace Caffeine::Terrain
