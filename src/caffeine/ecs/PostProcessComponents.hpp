#pragma once

#include "core/Types.hpp"
#include <cstring>

namespace Caffeine::ECS {

/// Modular post-processing stack — each effect can be toggled and tuned independently.
/// Executed on the GPU by Render::PostProcessStack (see docs/rendering/post-processing.md).
/// Attach to a camera entity; a scene without one uses PostProcessStack::defaults().

struct PostProcessAmbientOcclusion {
    bool enabled = false;
    f32 intensity = 1.0f;
    f32 radius = 0.5f;
    f32 bias = 0.025f;
};

struct PostProcessAntiAliasing {
    bool enabled = true;
    /// 0 = FXAA, 1 = TAA (temporal, jittered projection + history reprojection)
    u32 mode = 1;
    f32 sharpness = 0.5f;
};

struct PostProcessAutoExposure {
    bool enabled = false;
    f32 minExposure = 0.2f;
    f32 maxExposure = 4.0f;
    f32 adaptationSpeed = 1.0f;
    f32 compensation = 0.0f;
};

struct PostProcessBloom {
    bool enabled = false;
    f32 intensity = 0.0f;
    f32 threshold = 1.0f;
    f32 scatter = 0.7f;
};

struct PostProcessChromaticAberration {
    bool enabled = false;
    f32 intensity = 0.0f;
};

struct PostProcessColorGrading {
    bool enabled = true;
    f32 exposure = 1.0f;
    f32 contrast = 1.0f;
    f32 saturation = 1.0f;
    f32 temperature = 0.0f;
    f32 tint = 0.0f;
};

struct PostProcessDeferredFog {
    bool enabled = false;
    f32 density = 0.02f;
    f32 start = 10.0f;
    f32 end = 200.0f;
    f32 colorR = 0.7f;
    f32 colorG = 0.75f;
    f32 colorB = 0.85f;
};

struct PostProcessDepthOfField {
    bool enabled = false;
    f32 focusDistance = 10.0f;
    f32 aperture = 0.1f;
    f32 focalLength = 50.0f;
    f32 maxBlur = 1.0f;
};

struct PostProcessGrain {
    bool enabled = false;
    f32 intensity = 0.0f;
    f32 size = 1.0f;
};

struct PostProcessLensDistortion {
    bool enabled = false;
    f32 intensity = 0.0f;
};

struct PostProcessMotionBlur {
    bool enabled = false;
    f32 intensity = 0.0f;
    f32 maxVelocity = 1.0f;
};

struct PostProcessScreenSpaceReflections {
    bool enabled = false;
    f32 intensity = 0.5f;
    f32 maxRoughness = 0.6f;
    u32 maxSteps = 64;
};

struct PostProcessVignette {
    bool enabled = false;
    f32 intensity = 0.0f;
    f32 smoothness = 0.5f;
};

/// A colour and a gain for the dark, the middle and the bright part of the picture. White and 1 change nothing; a colour
/// tints without changing the brightness. Part of the colour grading: off when that is.
struct PostProcessColorTones {
    f32 shadowsR = 1.0f;
    f32 shadowsG = 1.0f;
    f32 shadowsB = 1.0f;
    f32 shadowsGain = 1.0f;
    f32 midtonesR = 1.0f;
    f32 midtonesG = 1.0f;
    f32 midtonesB = 1.0f;
    f32 midtonesGain = 1.0f;
    f32 highlightsR = 1.0f;
    f32 highlightsG = 1.0f;
    f32 highlightsB = 1.0f;
    f32 highlightsGain = 1.0f;
};

/// A `.cube` lookup table laid over the finished picture (display colours). Part of the colour grading.
struct PostProcessColorLut {
    char path[256] = {};
    f32 strength = 1.0f;
};

struct PostProcessComponent {
    bool enabled = true;

    PostProcessAmbientOcclusion ambientOcclusion;
    PostProcessAntiAliasing antiAliasing;
    PostProcessAutoExposure autoExposure;
    PostProcessBloom bloom;
    PostProcessChromaticAberration chromaticAberration;
    PostProcessColorGrading colorGrading;
    PostProcessDeferredFog deferredFog;
    PostProcessDepthOfField depthOfField;
    PostProcessGrain grain;
    PostProcessLensDistortion lensDistortion;
    PostProcessMotionBlur motionBlur;
    PostProcessScreenSpaceReflections screenSpaceReflections;
    PostProcessVignette vignette;

    /// Optional Lua module: onPostProcess(entityId, dt, api) for custom stacks / effect logic.
    char customEffectScript[256] = {};

    // Scenes store this struct as bytes: new members go at the end, so older scenes still load.
    PostProcessColorTones colorTones;
    PostProcessColorLut colorLut;

    // Legacy flat accessors (sync with modular fields for older code paths).
    f32 exposure() const { return colorGrading.exposure; }
    void setExposure(f32 v) { colorGrading.exposure = v; }

    f32 contrast() const { return colorGrading.contrast; }
    void setContrast(f32 v) { colorGrading.contrast = v; }

    f32 saturation() const { return colorGrading.saturation; }
    void setSaturation(f32 v) { colorGrading.saturation = v; }

    f32 vignetteIntensity() const { return vignette.intensity; }
    void setVignetteIntensity(f32 v) {
        vignette.intensity = v;
        vignette.enabled = v > 0.001f;
    }

    f32 bloomIntensity() const { return bloom.intensity; }
    void setBloomIntensity(f32 v) {
        bloom.intensity = v;
        bloom.enabled = v > 0.001f;
    }

    f32 chromaticIntensity() const { return chromaticAberration.intensity; }
    void setChromaticIntensity(f32 v) {
        chromaticAberration.intensity = v;
        chromaticAberration.enabled = v > 0.001f;
    }

    f32 filmGrainIntensity() const { return grain.intensity; }
    void setFilmGrainIntensity(f32 v) {
        grain.intensity = v;
        grain.enabled = v > 0.001f;
    }
};

}  // namespace Caffeine::ECS
