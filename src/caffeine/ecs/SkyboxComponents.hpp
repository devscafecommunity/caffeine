#pragma once

#include "core/Types.hpp"
#include "math/Vec3.hpp"

namespace Caffeine::ECS {

// Paths are relative to the engine assets root (e.g. assets/).
inline constexpr const char* kSkyboxPresetFiles[] = {
    "kenney_skyboxes/Skyboxes/skybox-day.png",
    "kenney_skyboxes/Skyboxes/skybox-night.png",
    "kenney_skyboxes/Skyboxes/skybox-morning.png",
    "kenney_skyboxes/Skyboxes/skybox-space.png",
    "kenney_skyboxes/Skyboxes/skybox-alien.png",
    "hdr-assets-texture/DaySkyHDRI027B_1K/DaySkyHDRI027B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/DaySkyHDRI067B_1K/DaySkyHDRI067B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/DaySkyHDRI068B_1K/DaySkyHDRI068B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/DaySkyHDRI069B_1K/DaySkyHDRI069B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/DaySkyHDRI070B_1K/DaySkyHDRI070B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/EveningSkyHDRI046B_1K/EveningSkyHDRI046B_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/NightSkyHDRI003_1K/NightSkyHDRI003_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/NightSkyHDRI008_1K/NightSkyHDRI008_1K_TONEMAPPED.jpg",
    "hdr-assets-texture/NightSkyHDRI014_1K/NightSkyHDRI014_1K_TONEMAPPED.jpg",
};
inline constexpr int kSkyboxPresetCount =
    static_cast<int>(sizeof(kSkyboxPresetFiles) / sizeof(kSkyboxPresetFiles[0]));

inline constexpr const char* kSkyboxPresetLabels[] = {
    "Kenney Day",
    "Kenney Night",
    "Kenney Morning",
    "Kenney Space",
    "Kenney Alien",
    "HDR Day 027",
    "HDR Day 067",
    "HDR Day 068",
    "HDR Day 069",
    "HDR Day 070",
    "HDR Evening 046",
    "HDR Night 003",
    "HDR Night 008",
    "HDR Night 014",
};

/// Copied into a new project. The clear sky is used when this file is missing.
inline constexpr const char* kDefaultProjectSkyPath = "assets/raw/sky/skybox-day.png";

struct SkyboxComponent {
    bool enabled = true;
    int  presetIndex = 0;
    f32  exposure = 1.0f;
    char customTexturePath[256] = {};
    /// How much of the light from below comes from the ground instead of the sky picture, 0..1. A sky photograph is blue
    /// under the horizon too; over soil or grass the shade is lit in their colour.
    f32  groundBounce = 0.0f;
    /// The mean colour of the ground, sRGB.
    Vec3 groundColor{0.36f, 0.31f, 0.24f};
    /// How much the trees of a terrain's vegetation shade the sky's light below them, 0..1 (0: as if they were not there).
    f32  canopyShade = 0.0f;
    /// What is left of the sky's light under closed crowns, sRGB: little, and the colour of leaves.
    Vec3 canopyColor{0.40f, 0.46f, 0.30f};
};

}  // namespace Caffeine::ECS
