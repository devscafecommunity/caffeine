#include "assets/CubeLut.hpp"

#include <algorithm>
#include <sstream>

namespace Caffeine::Assets {

CubeLut parseCubeLut(const std::string& text, std::string& error) {
    constexpr u32 kMaxSize = 128;
    CubeLut lut;
    std::istringstream lines(text);
    std::string line;
    f32 lo[3] = {0.0f, 0.0f, 0.0f};
    f32 hi[3] = {1.0f, 1.0f, 1.0f};
    while (std::getline(lines, line)) {
        std::istringstream words(line);
        std::string word;
        if (!(words >> word) || word[0] == '#' || word == "TITLE") continue;
        if (word == "LUT_1D_SIZE") {
            error = "a 1D table: export a 3D one";
            return {};
        }
        if (word == "LUT_3D_SIZE") {
            if (!(words >> lut.size) || lut.size < 2 || lut.size > kMaxSize) {
                error = "LUT_3D_SIZE must be 2 to 128";
                return {};
            }
            lut.colors.reserve(static_cast<usize>(lut.size) * lut.size * lut.size * 4);
            continue;
        }
        if (word == "DOMAIN_MIN" || word == "DOMAIN_MAX") {
            f32* bound = word == "DOMAIN_MIN" ? lo : hi;
            words >> bound[0] >> bound[1] >> bound[2];
            continue;
        }
        std::istringstream numbers(line);
        f32 rgb[3];
        if (!(numbers >> rgb[0] >> rgb[1] >> rgb[2])) continue;  // a keyword of some program
        for (f32 channel : rgb) lut.colors.push_back(std::clamp(channel, 0.0f, 1.0f));
        lut.colors.push_back(1.0f);
    }
    const bool plainDomain = std::all_of(lo, lo + 3, [](f32 v) { return v == 0.0f; }) &&
                             std::all_of(hi, hi + 3, [](f32 v) { return v == 1.0f; });
    if (!plainDomain) {
        error = "the table must cover 0 to 1";
        return {};
    }
    if (!lut.valid()) {
        error = lut.size == 0 ? "there is no LUT_3D_SIZE" : "the number of colours does not match LUT_3D_SIZE";
        return {};
    }
    return lut;
}

}  // namespace Caffeine::Assets
