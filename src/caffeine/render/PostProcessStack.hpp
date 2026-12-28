#pragma once

#include "core/Types.hpp"
#include "caffeine/photon/Photon.hpp"
#include "ecs/PostProcessComponents.hpp"
#include "math/Mat4.hpp"
#include "math/Vec2.hpp"
#include "math/Vec3.hpp"
#include "math/Vec4.hpp"

#include <string>
#include <vector>

namespace Caffeine::RHI {
class RenderDevice;
class CommandBuffer;
struct Texture;
struct Pipeline;
struct Sampler;
struct Shader;
}  // namespace Caffeine::RHI

namespace Caffeine::Render {

/// Scene weather for the composite pass: exponential height fog and screen-space rain. The default
/// (everything off) leaves the image untouched.
struct PostWeather {
    bool fog = false;
    f32 fogDensity = 0.0f;
    f32 fogHeightFalloff = 0.0f;
    f32 fogBaseHeight = 0.0f;
    f32 fogStart = 0.0f;
    f32 fogMaxOpacity = 0.0f;
    Vec3 fogColor{1.0f, 1.0f, 1.0f};  ///< linear
    f32 fogSkyBlend = 0.0f;
    f32 fogSunScatter = 0.0f;
    f32 fogSunExponent = 1.0f;
    Vec3 sunDirection{0.0f, 1.0f, 0.0f};  ///< toward the sun
    Vec3 sunColor{0.0f, 0.0f, 0.0f};      ///< linear radiance of the sun for the fog glow
    /// Equirectangular sky the fog takes its horizon colour from (nullptr = `horizon`).
    RHI::Texture* environment = nullptr;
    f32 environmentExposure = 0.0f;
    f32 environmentLod = 6.0f;
    Vec3 horizon{0.6f, 0.7f, 0.9f};

    /// A lightning flash: the colour of the light it adds to the fog (a = strength, 0 = none).
    Vec3 flashColor{0.75f, 0.82f, 1.0f};
    f32 flash = 0.0f;
    /// Light shafts: the sun's place on the screen (uv), their strength and whether the sun is ahead of the camera.
    Vec2 shaftSun{0.5f, 0.5f};
    f32 shafts = 0.0f;
    bool sunAhead = false;

    bool rain = false;
    f32 rainIntensity = 0.0f;
    f32 rainDropLength = 0.5f;
    f32 rainFallSpeed = 1.0f;
    Vec3 rainWind{0.0f, 0.0f, 0.0f};  ///< wind velocity in world space, m/s (gusts included): tilts the streaks
    f32 rainSplashes = 0.0f;          ///< 0..1: rings where drops meet surfaces that face up
    f32 rainBrightness = 0.6f;
    Vec3 rainColor{0.5f, 0.55f, 0.65f};  ///< linear, what a streak adds
};

/// The lights the fog catches, with their shadow maps. Same lights and units as the forward pass.
struct PostFogLight {
    static constexpr u32 kMaxLamps = 4;

    f32 strength = 0.0f;  ///< 0 = the pass does not run
    f32 distance = 80.0f;
    f32 forward = 0.6f;
    Vec3 sunColor{0.0f, 0.0f, 0.0f};  ///< linear, times its intensity
    /// The sun's shadow atlas (nullptr = nothing blocks the sun).
    RHI::Texture* sunShadow = nullptr;
    u32 cascades = 0;
    f32 cascadeEnds[3] = {};
    Mat4 sunVP[4];
    RHI::Texture* lampShadow[2] = {};
    Mat4 lampVP[2];
    u32 spotCount = 0;
    u32 areaCount = 0;
    Vec4 spotPosition[kMaxLamps];   ///< w range
    Vec4 spotDirection[kMaxLamps];  ///< w cosine of the half angle
    Vec4 spotColor[kMaxLamps];      ///< w index into `lampShadow` (-1 = none)
    Vec4 areaCentre[kMaxLamps];     ///< w index into `lampShadow` (-1 = none)
    Vec4 areaRight[kMaxLamps];
    Vec4 areaUp[kMaxLamps];
    Vec4 areaColor[kMaxLamps];
};

/// Photon's voxels and the sky, for the reflections of what is not on the screen.
struct PostReflections {
    RHI::Texture* voxels = nullptr;  ///< nullptr = the passes do not run
    RHI::Texture* radiance[3] = {};
    Vec4 levels[4];                  ///< xyz origin, w cell size
    RHI::Texture* environment = nullptr;
    f32 exposure = 0.0f;
    f32 lastLod = 0.0f;
};

/// What the scene pass produced for one view, plus where the display image goes.
struct PostProcessInputs {
    RHI::Texture* sceneColor = nullptr;  ///< RGBA16F linear HDR
    RHI::Texture* sceneDepth = nullptr;  ///< D32, created with Sampler usage
    u32 sceneWidth = 0;
    u32 sceneHeight = 0;
    RHI::Texture* output = nullptr;      ///< RGBA8 display target
    u32 outputWidth = 0;
    u32 outputHeight = 0;
    Mat4 proj;                           ///< projection used for the scene (P22/P23 linearise depth)
    Mat4 viewProj;                       ///< as rendered (jittered when TAA is on)
    Mat4 view = Mat4::identity();        ///< world→view rotation for G-buffer normals
    Mat4 prevViewProj;                   ///< last frame of the same view, unjittered
    Vec3 cameraPos;
    f32 deltaTime = 1.0f / 60.0f;
    f32 time = 0.0f;
    u32 frameIndex = 0;
    bool historyValid = false;           ///< false after a camera cut or resize
    Vec2 jitterPixels;                   ///< TAA sub-pixel offset applied to `proj`
    u64 viewId = 0;                      ///< separates TAA / eye-adaptation history per view
    PostWeather weather;                 ///< fog and rain (off by default)
    PostFogLight fogLight;               ///< light caught by the weather's fog (off by default)
    std::string lutFile;                 ///< the grading's `.cube` file on disk (empty = none)
    /// Multiplies the sky radiance the screen-space Photon fallback uses (weather: overcast, fog).
    Vec3 photonSkyTint{1.0f, 1.0f, 1.0f};
    ECS::PhotonGIComponent photon;       ///< Photon v0.1 GI settings for this view
    /// Minimal G-buffer produced by the scene pass (see GBufferTargets).
    /// Albedo alpha is 1 on GI-relevant surfaces, 0 on sky/grid/effects.
    RHI::Texture* gbufferAlbedo = nullptr;
    /// RGBA8: rg = octahedral world normal, b = roughness, a = metallic.
    RHI::Texture* gbufferNormalMaterial = nullptr;
    /// RGBA16F: D_t = direct diffuse + emissive (no IBL/SSR), a = share of the pixel left to the traced reflections.
    RHI::Texture* gbufferDirect = nullptr;
    /// Cascade-0 SH atlas produced by PhotonCascades (nullptr → screen fallback).
    /// Layout: 2×2 RGBA16F texels per probe, `photonGridW × photonGridH` probes.
    RHI::Texture* photonSH = nullptr;
    u32 photonGridW = 0;
    u32 photonGridH = 0;
    u32 photonS0 = 4;
    /// Second resolve target: S(t) = indirect irradiance / π, RGBA16F (alpha =
    /// validity). Written by the P5 resolve; consumed as S(t-1) next frame.
    RHI::Texture* photonS = nullptr;
    /// S(t-1), when valid: the resolve averages it into this frame (nullptr after a cut or a resize).
    RHI::Texture* photonSPrev = nullptr;
    PostReflections reflections;
    /// Weight of the present frame in the resolve's temporal average (high while the scene changes).
    f32 photonTemporalWeight = 0.15f;
};

/// GPU post-processing driven by ECS::PostProcessComponent: TAA, motion blur, depth of field,
/// SSAO, auto exposure, bloom, fog, colour grading, ACES tone mapping, lens effects, grain, FXAA.
/// Screen-space reflections run in the forward scene shader (it needs material data); the
/// stack only reports whether they are requested.
class PostProcessStack {
public:
    PostProcessStack() = default;
    ~PostProcessStack();
    PostProcessStack(const PostProcessStack&) = delete;
    PostProcessStack& operator=(const PostProcessStack&) = delete;

    bool init(RHI::RenderDevice* device);
    void shutdown();
    bool ready() const { return m_ready; }
    bool canReflect() const { return m_reflect && m_reflectApply; }

    /// Tone maps `inputs.sceneColor` into `inputs.output`. Call outside a render pass.
    void execute(RHI::CommandBuffer* cmd, const ECS::PostProcessComponent& settings,
                 const PostProcessInputs& inputs);

    /// Settings used when the camera has no PostProcessComponent: ACES + TAA.
    static ECS::PostProcessComponent defaults();
    /// Halton(2,3) sub-pixel offset in [-0.5, 0.5] pixels.
    static Vec2 taaJitter(u32 frameIndex);
    /// Effects whose result depends on previous frames (keep rendering while active).
    static bool isTemporal(const ECS::PostProcessComponent& settings);
    static bool usesTaa(const ECS::PostProcessComponent& settings);

private:
    struct ViewResources {
        u64 viewId = 0;
        u32 width = 0;
        u32 height = 0;
        u32 outWidth = 0;
        u32 outHeight = 0;
        u64 lastUsed = 0;
        RHI::Texture* history[2] = {nullptr, nullptr};
        u32 historyIndex = 0;
        bool historyValid = false;
        RHI::Texture* temp[2] = {nullptr, nullptr};
        RHI::Texture* ao = nullptr;
        RHI::Texture* aoBlur = nullptr;
        RHI::Texture* fogLight = nullptr;
        RHI::Texture* reflect = nullptr;
        RHI::Texture* luminance = nullptr;
        u32 luminanceMips = 0;
        RHI::Texture* adapted[2] = {nullptr, nullptr};
        u32 adaptedIndex = 0;
        bool adaptedValid = false;
        std::vector<RHI::Texture*> bloom;
        std::vector<u32> bloomWidths;
        std::vector<u32> bloomHeights;
        RHI::Texture* ldr = nullptr;
    };

    ViewResources* acquireView(const PostProcessInputs& inputs);
    void releaseView(ViewResources& view);
    RHI::Texture* createTarget(u32 width, u32 height, u32 format, u32 mipLevels = 1);
    RHI::Pipeline* createPass(RHI::Shader* fragment, u32 colorFormat, bool additive,
                              u32 extraColorFormat = 0);

    struct PassTexture {
        RHI::Texture* texture = nullptr;
        bool point = false;
    };
    void runPass(RHI::CommandBuffer* cmd, RHI::Pipeline* pipeline, RHI::Texture* target,
                 u32 width, u32 height, const PassTexture* textures, u32 textureCount,
                 const void* ubo, u32 uboSize, bool loadColor = false,
                 RHI::Texture* extraTarget = nullptr);

    RHI::RenderDevice* m_device = nullptr;
    bool m_ready = false;
    u64 m_frameCounter = 0;

    RHI::Shader* m_vertex = nullptr;
    /// A `.cube` table on the GPU; `texture` stays null while its file cannot be read.
    struct Lut {
        std::string file;
        i64 stamp = 0;
        RHI::Texture* texture = nullptr;
        u32 size = 0;
    };
    /// The table of `file`, read again when the file changes. Null when there is none.
    const Lut* acquireLut(const std::string& file);
    RHI::Texture* createLutTexture(const f32* rgba, u32 size);

    std::vector<Lut> m_luts;
    RHI::Texture* m_neutralLut = nullptr;
    std::vector<RHI::Shader*> m_shaders;
    RHI::Pipeline* m_luminance = nullptr;
    RHI::Pipeline* m_adapt = nullptr;
    RHI::Pipeline* m_bloomPrefilter = nullptr;
    RHI::Pipeline* m_bloomDown = nullptr;
    RHI::Pipeline* m_bloomUp = nullptr;
    RHI::Pipeline* m_ssao = nullptr;
    RHI::Pipeline* m_ssaoBlur = nullptr;
    RHI::Pipeline* m_fogLight = nullptr;
    RHI::Pipeline* m_reflect = nullptr;
    RHI::Pipeline* m_reflectApply = nullptr;
    RHI::Pipeline* m_dof = nullptr;
    RHI::Pipeline* m_motionBlur = nullptr;
    RHI::Pipeline* m_taa = nullptr;
    RHI::Pipeline* m_photon = nullptr;
    /// P2 compute path resolve (SH-L1 atlas → irradiance).
    RHI::Pipeline* m_photonResolve = nullptr;
    RHI::Pipeline* m_composite = nullptr;
    RHI::Pipeline* m_fxaa = nullptr;
    RHI::Sampler* m_linear = nullptr;
    RHI::Sampler* m_point = nullptr;

    std::vector<ViewResources> m_views;
};

}  // namespace Caffeine::Render
