#pragma once

#include "core/Types.hpp"

#include <string>
#include <vector>

namespace Caffeine::Assets {

/// A 3D colour lookup table from a `.cube` file (Adobe/Resolve): what each display colour becomes.
struct CubeLut {
    u32 size = 0;             ///< entries a side
    std::vector<f32> colors;  ///< rgba per entry, red fastest, then green, then blue

    bool valid() const { return size >= 2 && colors.size() == static_cast<usize>(size) * size * size * 4; }
};

/// Reads the text of a `.cube` file. On failure the table is not valid and `error` says why.
CubeLut parseCubeLut(const std::string& text, std::string& error);

}  // namespace Caffeine::Assets
