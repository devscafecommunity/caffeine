#include "render/PostProcessStack.hpp"

#include "assets/CubeLut.hpp"

#include "debug/LogSystem.hpp"
#include "debug/Profiler.hpp"
#include "render/GpuProfile.hpp"
#include "render/ShaderBytecode.hpp"
#include "rhi/CommandBuffer.hpp"
#include "rhi/RenderDevice.hpp"

#include <algorithm>
#include <cmath>
#include <cstring>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <string>

namespace Caffeine::Render {
namespace {

constexpr u32 kLuminanceSize = 256;
constexpr u32 kMaxBloomLevels = 6;
constexpr u32 kMaxViews = 4;

struct Vec4f {
    float x = 0.0f, y = 0.0f, z = 0.0f, w = 0.0f;
};

struct AdaptUBO {
    Vec4f params;
};

struct BloomUBO {
    Vec4f texel;
    Vec4f params;
};

struct SsaoUBO {
    Vec4f proj;
    Vec4f texel;
    Vec4f params;
};

struct BlurUBO {
    Vec4f texel;
};

/// Must match ReflectUBO in post_reflect.frag.
struct ReflectUBO {
    float viewProj[16];
    float invViewProj[16];
    Vec4f camera;
    Vec4f proj;
    Vec4 levels[4];
    Vec4f sky;
    Vec4f skyLod;
};

/// Must match FogLightUBO in post_fog_light.frag.
struct FogLightUBO {
    float invViewProj[16];
    float view[16];
    float sunVP[4][16];
    float lampVP[2][16];
    Vec4f sunSplits;
    Vec4f camera;
    Vec4f fog;
    Vec4f params;
    Vec4f sunDir;
    Vec4f sunColor;
    Vec4f counts;
    Vec4 spotPosition[PostFogLight::kMaxLamps];
    Vec4 spotDirection[PostFogLight::kMaxLamps];
    Vec4 spotColor[PostFogLight::kMaxLamps];
    Vec4 areaCentre[PostFogLight::kMaxLamps];
    Vec4 areaRight[PostFogLight::kMaxLamps];
    Vec4 areaUp[PostFogLight::kMaxLamps];
    Vec4 areaColor[PostFogLight::kMaxLamps];
};
static_assert(sizeof(FogLightUBO) == 8 * 64 + (7 + 28) * 16);

struct DofUBO {
    Vec4f proj;
    Vec4f texel;
    Vec4f params;
};

struct MotionUBO {
    float invViewProj[16];
    float prevViewProj[16];
    Vec4f params;
};

struct TaaUBO {
    float invViewProj[16];
    float prevViewProj[16];
    Vec4f texel;
    Vec4f params;
};

struct PhotonUBO {
    Vec4f proj;
    Vec4f projExtra;
    Vec4f texel;
    Vec4f params0;
    Vec4f params1;
    Vec4f tint;
    float view[16];  // world→view; rotates G-buffer normals into the tracing space
};

/// Must match PhotonResolveUBO in post_photon_resolve.frag.
struct PhotonResolveUBO {
    Vec4f proj;    // P00, P11, P22, P23
    Vec4f extra;   // P32, s0, grid width, grid height
    Vec4f texel;   // 1/W, 1/H, frame, enabled
    Vec4f params;  // intensity, sky intensity, tau_p, gamma_n
    float view[16];  // world→view
    Vec4f sky;       // rgb sky radiance, a debug view
    float invView[16];       // view→world
    float prevViewProj[16];  // world→previous clip space (unjittered)
    Vec4f history;           // x 1 when S(t-1) is bound and valid, y weight of the current frame
};

// std140 contract with post_photon_resolve.frag.
static_assert(sizeof(PhotonResolveUBO) == 288,
              "PhotonResolveUBO must match the GLSL std140 layout");

struct CompositeUBO {
    float invViewProj[16];
    Vec4f camera;
    Vec4f proj;
    Vec4f texel;
    Vec4f exposure;
    Vec4f exposureRange;
    Vec4f grading;
    Vec4f bloom;
    Vec4f fog;
    Vec4f fogColor;
    Vec4f ao;
    Vec4f lens;
    Vec4f grain;
    Vec4f flags;
    Vec4f wFogA;
    Vec4f wFogB;
    Vec4f wFogColor;
    Vec4f wSunDir;
    Vec4f wSunColor;
    Vec4f wSky;
    Vec4f wHorizon;
    Vec4f rainA;
    Vec4f rainB;
    Vec4f rainColor;
    Vec4f rainWind;
    Vec4f flash;
    Vec4f shafts;
    Vec4f shadows;
    Vec4f midtones;
    Vec4f highlights;
    Vec4f lut;
    Vec4f fogLight;
};

/// The multiplier of one tone: its colour without its brightness, times its gain.
Vec4f toneOf(f32 r, f32 g, f32 b, f32 gain) {
    const f32 luma = std::max(0.2126f * r + 0.7152f * g + 0.0722f * b, 0.01f);
    const f32 scale = std::max(gain, 0.0f) / luma;
    return {r * scale, g * scale, b * scale, 0.0f};
}

u16 halfOf(f32 value) {  // for 0..1: no sign, no infinity
    if (value < 6.1035156e-5f) return static_cast<u16>(std::lround(value * 16777216.0f));
    int exponent = 0;
    const f32 mantissa = std::frexp(value, &exponent);
    const int bits = static_cast<int>(std::lround((mantissa * 2.0f - 1.0f) * 1024.0f));
    return static_cast<u16>(((exponent + 14) << 10) + bits);
}

struct FxaaUBO {
    Vec4f texel;
    Vec4f params;
};

f32 halton(u32 index, u32 base) {
    f32 f = 1.0f;
    f32 r = 0.0f;
    while (index > 0) {
        f /= static_cast<f32>(base);
        r += f * static_cast<f32>(index % base);
        index /= base;
    }
    return r;
}

f32 srgbToLinear(f32 c) {
    c = std::clamp(c, 0.0f, 1.0f);
    return c <= 0.04045f ? c / 12.92f : std::pow((c + 0.055f) / 1.055f, 2.4f);
}

Vec4f projParams(const Mat4& proj) {
    return {proj(0, 0), proj(1, 1), proj(2, 2), proj(2, 3)};
}

}  // namespace

PostProcessStack::~PostProcessStack() {
    shutdown();
}

ECS::PostProcessComponent PostProcessStack::defaults() {
    ECS::PostProcessComponent settings;
    settings.colorGrading.enabled = true;
    settings.antiAliasing.enabled = true;
    settings.antiAliasing.mode = 1;
    settings.ambientOcclusion.enabled = true;
    settings.ambientOcclusion.intensity = 0.85f;
    settings.ambientOcclusion.radius = 0.45f;
    settings.ambientOcclusion.bias = 0.02f;
    return settings;
}

Vec2 PostProcessStack::taaJitter(u32 frameIndex) {
    const u32 i = (frameIndex % 8u) + 1u;
    return Vec2(halton(i, 2) - 0.5f, halton(i, 3) - 0.5f);
}

bool PostProcessStack::usesTaa(const ECS::PostProcessComponent& settings) {
    return settings.enabled && settings.antiAliasing.enabled && settings.antiAliasing.mode == 1;
}

bool PostProcessStack::isTemporal(const ECS::PostProcessComponent& settings) {
    if (!settings.enabled) return false;
    return usesTaa(settings) || settings.autoExposure.enabled ||
           (settings.grain.enabled && settings.grain.intensity > 0.0f);
}

bool PostProcessStack::init(RHI::RenderDevice* device) {
    shutdown();
    if (!device || !device->isInitialized()) return false;
    m_device = device;

    m_vertex = createBuiltinShader(device, BuiltinShader::FullscreenVertex, RHI::ShaderStage::Vertex, 0);
    if (!m_vertex) {
        shutdown();
        return false;
    }
    auto frag = [&](BuiltinShader shader, u32 samplers) {
        RHI::Shader* s =
            createBuiltinShader(device, shader, RHI::ShaderStage::Fragment, 1, samplers);
        if (s) m_shaders.push_back(s);
        return s;
    };
    constexpr u32 kR16F = static_cast<u32>(RHI::TextureFormat::R16_FLOAT);
    constexpr u32 kHdr = static_cast<u32>(RHI::TextureFormat::R16G16B16A16_FLOAT);
    constexpr u32 kLdr = static_cast<u32>(RHI::TextureFormat::R8G8B8A8_UNORM);

    m_luminance = createPass(frag(BuiltinShader::PostLuminanceFragment, 1), kR16F, false);
    m_adapt = createPass(frag(BuiltinShader::PostAdaptFragment, 2), kR16F, false);
    m_bloomPrefilter = createPass(frag(BuiltinShader::PostBloomPrefilterFragment, 1), kHdr, false);
    RHI::Shader* down = frag(BuiltinShader::PostBloomDownFragment, 1);
    m_bloomDown = createPass(down, kHdr, false);
    m_bloomUp = createPass(frag(BuiltinShader::PostBloomUpFragment, 1), kHdr, true);
    m_ssao = createPass(frag(BuiltinShader::PostSsaoFragment, 1), kHdr, false);
    m_ssaoBlur = createPass(frag(BuiltinShader::PostSsaoBlurFragment, 1), kHdr, false);
    m_reflect = createPass(frag(BuiltinShader::PostReflectFragment, 9), kHdr, false);
    m_reflectApply = createPass(frag(BuiltinShader::PostReflectApplyFragment, 6), kHdr, false);
    m_fogLight = createPass(frag(BuiltinShader::PostFogLightFragment, 4), kHdr, false);
    m_dof = createPass(frag(BuiltinShader::PostDofFragment, 2), kHdr, false);
    m_motionBlur = createPass(frag(BuiltinShader::PostMotionBlurFragment, 2), kHdr, false);
    m_taa = createPass(frag(BuiltinShader::PostTaaFragment, 3), kHdr, false);
    m_photon = createPass(frag(BuiltinShader::PostPhotonFragment, 4), kHdr, false);
    m_photonResolve =
        createPass(frag(BuiltinShader::PostPhotonResolveFragment, 6), kHdr, false, kHdr);
    m_composite = createPass(frag(BuiltinShader::PostCompositeFragment, 8), kLdr, false);
    m_fxaa = createPass(frag(BuiltinShader::PostFxaaFragment, 1), kLdr, false);

    RHI::SamplerDesc linear;
    linear.linearFilter = true;
    linear.clampToEdge = true;
    m_linear = device->createSampler(linear);
    RHI::SamplerDesc point;
    point.linearFilter = false;
    point.clampToEdge = true;
    m_point = device->createSampler(point);

    std::vector<f32> neutral;
    for (u32 i = 0; i < 8; ++i) {
        neutral.insert(neutral.end(), {static_cast<f32>(i & 1u), static_cast<f32>((i >> 1u) & 1u),
                                       static_cast<f32>((i >> 2u) & 1u), 1.0f});
    }
    m_neutralLut = createLutTexture(neutral.data(), 2);

    m_ready = m_composite && m_linear && m_point && m_neutralLut;
    return m_ready;
}

void PostProcessStack::shutdown() {
    if (m_device) {
        for (ViewResources& view : m_views) releaseView(view);
        RHI::Pipeline* pipelines[] = {m_luminance, m_adapt, m_bloomPrefilter, m_bloomDown,
                                      m_bloomUp, m_ssao, m_ssaoBlur, m_fogLight, m_reflect, m_reflectApply, m_dof, m_motionBlur,
                                      m_taa, m_photon, m_photonResolve, m_composite, m_fxaa};
        for (RHI::Pipeline* p : pipelines) {
            if (p) m_device->destroyPipeline(p);
        }
        for (RHI::Shader* s : m_shaders) m_device->destroyShader(s);
        for (Lut& lut : m_luts) {
            if (lut.texture) m_device->destroyTexture(lut.texture);
        }
        if (m_neutralLut) m_device->destroyTexture(m_neutralLut);
        if (m_vertex) m_device->destroyShader(m_vertex);
        if (m_linear) m_device->destroySampler(m_linear);
        if (m_point) m_device->destroySampler(m_point);
    }
    m_views.clear();
    m_shaders.clear();
    m_luts.clear();
    m_neutralLut = nullptr;
    m_vertex = nullptr;
    m_luminance = m_adapt = m_bloomPrefilter = m_bloomDown = m_bloomUp = nullptr;
    m_ssao = m_ssaoBlur = m_fogLight = m_reflect = m_reflectApply = m_dof = m_motionBlur = m_taa = m_composite = m_fxaa = nullptr;
    m_linear = nullptr;
    m_point = nullptr;
    m_device = nullptr;
    m_ready = false;
}

RHI::Pipeline* PostProcessStack::createPass(RHI::Shader* fragment, u32 colorFormat,
                                            bool additive, u32 extraColorFormat) {
    if (!m_device || !m_vertex || !fragment) return nullptr;
    RHI::GraphicsPipelineDesc desc{};
    desc.colorFormat = static_cast<RHI::TextureFormat>(colorFormat);
    desc.depthTest = false;
    desc.depthWrite = false;
    desc.blendMode = additive ? RHI::BlendMode::Additive : RHI::BlendMode::None;
    if (extraColorFormat != 0) {
        desc.numColorTargets = 2;
        desc.extraColorFormats[0] = static_cast<RHI::TextureFormat>(extraColorFormat);
    }
    return m_device->createGraphicsPipeline(m_vertex, fragment, desc);
}

RHI::Texture* PostProcessStack::createTarget(u32 width, u32 height, u32 format, u32 mipLevels) {
    RHI::TextureDesc desc;
    desc.width = std::max(width, 1u);
    desc.height = std::max(height, 1u);
    desc.format = static_cast<RHI::TextureFormat>(format);
    desc.usage = RHI::TextureUsage::Sampler | RHI::TextureUsage::ColorTarget;
    desc.mipLevels = std::max(mipLevels, 1u);
    return m_device->createTexture(desc);
}

void PostProcessStack::releaseView(ViewResources& view) {
    if (!m_device) return;
    auto drop = [&](RHI::Texture*& t) {
        if (t) m_device->destroyTexture(t);
        t = nullptr;
    };
    drop(view.history[0]);
    drop(view.history[1]);
    drop(view.temp[0]);
    drop(view.temp[1]);
    drop(view.ao);
    drop(view.aoBlur);
    drop(view.fogLight);
    drop(view.reflect);
    drop(view.luminance);
    drop(view.adapted[0]);
    drop(view.adapted[1]);
    drop(view.ldr);
    for (RHI::Texture*& t : view.bloom) drop(t);
    view.bloom.clear();
    view.bloomWidths.clear();
    view.bloomHeights.clear();
    view.historyValid = false;
    view.adaptedValid = false;
}

PostProcessStack::ViewResources* PostProcessStack::acquireView(const PostProcessInputs& inputs) {
    ++m_frameCounter;
    for (ViewResources& view : m_views) {
        if (view.viewId != inputs.viewId) continue;
        if (view.width != inputs.sceneWidth || view.height != inputs.sceneHeight ||
            view.outWidth != inputs.outputWidth || view.outHeight != inputs.outputHeight) {
            releaseView(view);
            view.width = inputs.sceneWidth;
            view.height = inputs.sceneHeight;
            view.outWidth = inputs.outputWidth;
            view.outHeight = inputs.outputHeight;
        }
        view.lastUsed = m_frameCounter;
        return &view;
    }
    if (m_views.size() >= kMaxViews) {
        auto oldest = std::min_element(m_views.begin(), m_views.end(),
                                       [](const ViewResources& a, const ViewResources& b) {
                                           return a.lastUsed < b.lastUsed;
                                       });
        releaseView(*oldest);
        m_views.erase(oldest);
    }
    ViewResources view;
    view.viewId = inputs.viewId;
    view.width = inputs.sceneWidth;
    view.height = inputs.sceneHeight;
    view.outWidth = inputs.outputWidth;
    view.outHeight = inputs.outputHeight;
    view.lastUsed = m_frameCounter;
    m_views.push_back(view);
    return &m_views.back();
}

RHI::Texture* PostProcessStack::createLutTexture(const f32* rgba, u32 size) {
    std::vector<u16> texels(static_cast<usize>(size) * size * size * 4);
    std::transform(rgba, rgba + texels.size(), texels.begin(), halfOf);
    RHI::TextureDesc desc;
    desc.width = desc.height = desc.depth = size;
    desc.format = RHI::TextureFormat::R16G16B16A16_FLOAT;
    desc.type = RHI::TextureType::Texture3D;
    RHI::Texture* texture = m_device->createTexture(desc);
    if (texture && !m_device->uploadTexture3D(texture, texels.data(), size, size, size, 8)) {
        m_device->destroyTexture(texture);
        return nullptr;
    }
    return texture;
}

const PostProcessStack::Lut* PostProcessStack::acquireLut(const std::string& file) {
    if (file.empty()) return nullptr;
    std::error_code missing;
    const auto written = std::filesystem::last_write_time(file, missing);
    const i64 stamp = missing ? -1 : static_cast<i64>(written.time_since_epoch().count());
    auto found = std::find_if(m_luts.begin(), m_luts.end(), [&](const Lut& lut) { return lut.file == file; });
    if (found == m_luts.end()) {
        m_luts.push_back({file, 0, nullptr, 0});
        found = m_luts.end() - 1;
    }
    if (found->stamp != stamp) {
        found->stamp = stamp;
        if (found->texture) m_device->destroyTexture(found->texture);
        found->texture = nullptr;
        std::ifstream in(file, std::ios::binary);
        const std::string text((std::istreambuf_iterator<char>(in)), std::istreambuf_iterator<char>());
        std::string error;
        const Assets::CubeLut lut = Assets::parseCubeLut(text, error);
        if (lut.valid()) {
            found->texture = createLutTexture(lut.colors.data(), lut.size);
            found->size = lut.size;
        } else {
            CF_WARN("Render", "Colour LUT %s: %s", file.c_str(), error.c_str());
        }
    }
    return found->texture ? &*found : nullptr;
}

void PostProcessStack::runPass(RHI::CommandBuffer* cmd, RHI::Pipeline* pipeline,
                               RHI::Texture* target, u32 width, u32 height,
                               const PassTexture* textures, u32 textureCount, const void* ubo,
                               u32 uboSize, bool loadColor, RHI::Texture* extraTarget) {
    if (!pipeline || !target) return;
    RHI::RenderPassDesc pass;
    pass.colorTarget = target;
    if (extraTarget) {
        pass.numColorTargets = 2;
        pass.extraColorTargets[0] = extraTarget;
    }
    pass.loadColor = loadColor;
    pass.cycle = !loadColor;
    pass.clearColor[0] = pass.clearColor[1] = pass.clearColor[2] = 0.0f;
    pass.clearColor[3] = 1.0f;
    cmd->beginRenderPass(pass);
    cmd->bindPipeline(pipeline);
    cmd->setViewport(0.0f, 0.0f, static_cast<f32>(width), static_cast<f32>(height));
    for (u32 i = 0; i < textureCount; ++i) {
        cmd->bindTexture(textures[i].texture, i, textures[i].point ? m_point : m_linear);
    }
    if (ubo && uboSize > 0) {
        cmd->pushUniformData(RHI::ShaderStage::Fragment, 0, ubo, uboSize);
    }
    cmd->draw(3);
    cmd->endRenderPass();
}

void PostProcessStack::execute(RHI::CommandBuffer* cmd, const ECS::PostProcessComponent& in,
                               const PostProcessInputs& inputs) {
    if (!m_ready || !cmd || !inputs.sceneColor || !inputs.sceneDepth || !inputs.output ||
        inputs.sceneWidth == 0 || inputs.sceneHeight == 0 || inputs.outputWidth == 0 ||
        inputs.outputHeight == 0) {
        return;
    }
    CF_GPU_SCOPE(cmd, "PostProcessStack::execute");
    ViewResources* view = acquireView(inputs);
    if (!view) return;

    const bool on = in.enabled;
    const u32 w = inputs.sceneWidth;
    const u32 h = inputs.sceneHeight;
    constexpr u32 kHdr = static_cast<u32>(RHI::TextureFormat::R16G16B16A16_FLOAT);
    constexpr u32 kR16F = static_cast<u32>(RHI::TextureFormat::R16_FLOAT);
    constexpr u32 kLdr = static_cast<u32>(RHI::TextureFormat::R8G8B8A8_UNORM);
    const Vec4f texel{1.0f / static_cast<f32>(w), 1.0f / static_cast<f32>(h),
                      static_cast<f32>(inputs.frameIndex % 64u), 0.0f};
    const Mat4 invViewProj = inputs.viewProj.inverted();

    RHI::Texture* source = inputs.sceneColor;
    auto ensure = [&](RHI::Texture*& t, u32 tw, u32 th, u32 format) {
        if (!t) t = createTarget(tw, th, format);
        return t != nullptr;
    };
    u32 tempIndex = 0;
    auto nextTemp = [&]() -> RHI::Texture* {
        RHI::Texture*& t = view->temp[tempIndex];
        tempIndex ^= 1u;
        ensure(t, w, h, kHdr);
        return t;
    };

    // Photon runs before TAA so its stochastic near-field samples are
    // accumulated by the temporal resolve.
    if (inputs.photon.enabled && inputs.photon.quality != ECS::PhotonQuality::Off) {
        if (inputs.photonSH && inputs.photonGridW > 0 && inputs.photonGridH > 0 &&
            inputs.gbufferAlbedo && inputs.gbufferNormalMaterial && inputs.photonS &&
            m_photonResolve) {
            // P2 compute path: diffuse resolve of the cascade-0 SH atlas.
            CF_GPU_SCOPE(cmd, "Post::photonResolve");
            RHI::Texture* target = nextTemp();
            if (target) {
                PhotonResolveUBO ubo{};
                ubo.proj = projParams(inputs.proj);
                ubo.extra = {inputs.proj(3, 2), static_cast<f32>(inputs.photonS0),
                             static_cast<f32>(inputs.photonGridW),
                             static_cast<f32>(inputs.photonGridH)};
                ubo.texel = {1.0f / static_cast<f32>(w), 1.0f / static_cast<f32>(h),
                             static_cast<f32>(inputs.frameIndex % 64u), 1.0f};
                ubo.params = {std::clamp(inputs.photon.intensity, 0.0f, 8.0f),
                              std::clamp(inputs.photon.skyIntensity, 0.0f, 8.0f),
                              0.5f,   // tau_p (spec §9.3 / §10)
                              8.0f};  // gamma_n
                std::memcpy(ubo.view, inputs.view.data(), sizeof(ubo.view));
                const f32 sky = std::max(inputs.photon.skyIntensity, 0.0f);
                ubo.sky = {ECS::kPhotonSkyRadiance[0] * inputs.photonSkyTint.x * sky,
                           ECS::kPhotonSkyRadiance[1] * inputs.photonSkyTint.y * sky,
                           ECS::kPhotonSkyRadiance[2] * inputs.photonSkyTint.z * sky,
                           static_cast<f32>(std::clamp(static_cast<int>(inputs.photon.debugView), 0, 2))};

                // The previous frame's S, when there is one: the resolve averages it in (see the shader).
                const bool history = inputs.photonSPrev && inputs.historyValid;
                const Mat4 invView = inputs.view.inverted();
                std::memcpy(ubo.invView, invView.data(), sizeof(ubo.invView));
                std::memcpy(ubo.prevViewProj, inputs.prevViewProj.data(), sizeof(ubo.prevViewProj));
                ubo.history = {history ? 1.0f : 0.0f, std::clamp(inputs.photonTemporalWeight, 0.02f, 1.0f), 0.0f, 0.0f};

                const PassTexture tex[6] = {
                    {source, false},
                    {inputs.sceneDepth, true},
                    {inputs.gbufferAlbedo, false},
                    {inputs.gbufferNormalMaterial, false},
                    {inputs.photonSH, true},
                    {history ? inputs.photonSPrev : inputs.photonSH, false},
                };
                runPass(cmd, m_photonResolve, target, w, h, tex, 6, &ubo, sizeof(ubo),
                        false, inputs.photonS);
                source = target;
            }
            const PostReflections& mirror = inputs.reflections;
            const u32 halfW = (w + 1) / 2;
            const u32 halfH = (h + 1) / 2;
            if (mirror.voxels && inputs.gbufferDirect && canReflect() && ensure(view->reflect, halfW, halfH, kHdr)) {
                CF_GPU_SCOPE(cmd, "Post::reflections");
                constexpr f32 kSmallestShare = 0.004f;  // less than one step of the display at white
                ReflectUBO ubo{};
                std::memcpy(ubo.viewProj, inputs.viewProj.data(), sizeof(ubo.viewProj));
                std::memcpy(ubo.invViewProj, invViewProj.data(), sizeof(ubo.invViewProj));
                ubo.camera = {inputs.cameraPos.x, inputs.cameraPos.y, inputs.cameraPos.z, kSmallestShare};
                ubo.proj = {inputs.proj(2, 2), inputs.proj(2, 3), 30.0f, 0.0f};
                std::copy_n(mirror.levels, 4, ubo.levels);
                const f32 sky = std::max(inputs.photon.skyIntensity, 0.0f);
                ubo.sky = {ECS::kPhotonSkyRadiance[0] * inputs.photonSkyTint.x * sky,
                           ECS::kPhotonSkyRadiance[1] * inputs.photonSkyTint.y * sky,
                           ECS::kPhotonSkyRadiance[2] * inputs.photonSkyTint.z * sky,
                           mirror.environment ? mirror.exposure : 0.0f};
                ubo.skyLod = {mirror.lastLod, 0.0f, 0.0f, 0.0f};
                const PassTexture rays[9] = {{source, false},
                                             {inputs.sceneDepth, true},
                                             {inputs.gbufferNormalMaterial, true},
                                             {inputs.gbufferDirect, true},
                                             {mirror.voxels, true},
                                             {mirror.radiance[0], true},
                                             {mirror.radiance[1], true},
                                             {mirror.radiance[2], true},
                                             {mirror.environment ? mirror.environment : source, false}};
                runPass(cmd, m_reflect, view->reflect, halfW, halfH, rays, 9, &ubo, sizeof(ubo));

                RHI::Texture* mirrored = nextTemp();
                const Vec4f terms{inputs.proj(2, 2), inputs.proj(2, 3), kSmallestShare, 0.0f};
                const PassTexture apply[6] = {{source, true},
                                              {inputs.sceneDepth, true},
                                              {inputs.gbufferNormalMaterial, true},
                                              {inputs.gbufferDirect, true},
                                              {inputs.gbufferAlbedo, true},
                                              {view->reflect, true}};
                runPass(cmd, m_reflectApply, mirrored, w, h, apply, 6, &terms, sizeof(terms));
                source = mirrored;
            }
        } else if (m_photon) {
            CF_GPU_SCOPE(cmd, "Post::photon");
            RHI::Texture* target = nextTemp();
            if (target) {
                PhotonUBO ubo{};
                ubo.proj = projParams(inputs.proj);
                // x: P32 (-1 perspective, 0 orthographic); y: G-buffer valid flag.
                const bool gbufferValid = inputs.gbufferAlbedo && inputs.gbufferNormalMaterial;
                ubo.projExtra = {inputs.proj(3, 2), gbufferValid ? 1.0f : 0.0f, 0.0f, 0.0f};
                ubo.texel = {1.0f / static_cast<f32>(w), 1.0f / static_cast<f32>(h),
                             static_cast<f32>(inputs.frameIndex % 64u), 1.0f};
                std::memcpy(ubo.view, inputs.view.data(), sizeof(ubo.view));
                // One budget table shared with the editor: Off/Eco/Low/Balanced/High.
                const ECS::PhotonFallbackBudget budget =
                    ECS::photonFallbackBudget(inputs.photon.quality);
                const int rays = static_cast<int>(budget.rays);
                const int steps = static_cast<int>(budget.steps);
                ubo.params0 = {std::clamp(inputs.photon.intensity, 0.0f, 8.0f),
                               std::max(inputs.photon.radius, 0.1f),
                               std::max(inputs.photon.thickness, 0.005f),
                               std::clamp(inputs.photon.skyIntensity, 0.0f, 8.0f)};
                ubo.params1 = {std::clamp(inputs.photon.ambientIntensity, 0.0f, 4.0f),
                               static_cast<f32>(std::clamp(static_cast<int>(inputs.photon.cascades), 1, 6)),
                               static_cast<f32>(steps), static_cast<f32>(rays)};
                ubo.tint = {std::clamp(inputs.photon.tintR, 0.0f, 2.0f),
                            std::clamp(inputs.photon.tintG, 0.0f, 2.0f),
                            std::clamp(inputs.photon.tintB, 0.0f, 2.0f),
                            static_cast<f32>(std::clamp(static_cast<int>(inputs.photon.debugView), 0, 2))};
                const PassTexture tex[4] = {
                    {source, false},
                    {inputs.sceneDepth, true},
                    {gbufferValid ? inputs.gbufferAlbedo : source, false},
                    {gbufferValid ? inputs.gbufferNormalMaterial : source, false},
                };
                runPass(cmd, m_photon, target, w, h, tex, 4, &ubo, sizeof(ubo));
                source = target;
            }
        }
    }

    // Temporal AA resolves the jittered scene against last frame's history.
    if (on && usesTaa(in) && m_taa && ensure(view->history[0], w, h, kHdr) &&
        ensure(view->history[1], w, h, kHdr)) {
        CF_GPU_SCOPE(cmd, "Post::taa");
        const u32 writeIndex = view->historyIndex ^ 1u;
        TaaUBO ubo{};
        std::memcpy(ubo.invViewProj, invViewProj.data(), sizeof(ubo.invViewProj));
        std::memcpy(ubo.prevViewProj, inputs.prevViewProj.data(), sizeof(ubo.prevViewProj));
        ubo.texel = texel;
        ubo.params = {(view->historyValid && inputs.historyValid) ? 1.0f : 0.0f, 0.9f, 0.0f, 0.0f};
        const PassTexture tex[3] = {{source, false}, {view->history[view->historyIndex], false},
                                    {inputs.sceneDepth, true}};
        runPass(cmd, m_taa, view->history[writeIndex], w, h, tex, 3, &ubo, sizeof(ubo));
        view->historyIndex = writeIndex;
        view->historyValid = true;
        source = view->history[writeIndex];
    } else {
        view->historyValid = false;
    }

    if (on && in.motionBlur.enabled && in.motionBlur.intensity > 0.0f && m_motionBlur &&
        inputs.historyValid) {
        CF_GPU_SCOPE(cmd, "Post::motionBlur");
        RHI::Texture* target = nextTemp();
        MotionUBO ubo{};
        std::memcpy(ubo.invViewProj, invViewProj.data(), sizeof(ubo.invViewProj));
        std::memcpy(ubo.prevViewProj, inputs.prevViewProj.data(), sizeof(ubo.prevViewProj));
        ubo.params = {std::clamp(in.motionBlur.intensity, 0.0f, 1.0f), 12.0f,
                      std::clamp(in.motionBlur.maxVelocity, 0.0f, 4.0f) * 0.05f, 0.0f};
        const PassTexture tex[2] = {{source, false}, {inputs.sceneDepth, true}};
        runPass(cmd, m_motionBlur, target, w, h, tex, 2, &ubo, sizeof(ubo));
        source = target;
    }

    if (on && in.depthOfField.enabled && in.depthOfField.maxBlur > 0.0f && m_dof) {
        CF_GPU_SCOPE(cmd, "Post::depthOfField");
        RHI::Texture* target = nextTemp();
        DofUBO ubo{};
        ubo.proj = projParams(inputs.proj);
        ubo.texel = texel;
        ubo.params = {in.depthOfField.focusDistance, in.depthOfField.aperture,
                      in.depthOfField.focalLength,
                      std::clamp(in.depthOfField.maxBlur, 0.0f, 2.0f) * 12.0f *
                          (static_cast<f32>(h) / 1080.0f)};
        const PassTexture tex[2] = {{source, false}, {inputs.sceneDepth, true}};
        runPass(cmd, m_dof, target, w, h, tex, 2, &ubo, sizeof(ubo));
        source = target;
    }

    RHI::Texture* aoTexture = nullptr;
    if (on && in.ambientOcclusion.enabled && in.ambientOcclusion.intensity > 0.0f && m_ssao &&
        m_ssaoBlur && ensure(view->ao, w, h, kHdr) && ensure(view->aoBlur, w, h, kHdr)) {
        CF_GPU_SCOPE(cmd, "Post::ssao");
        SsaoUBO ubo{};
        ubo.proj = projParams(inputs.proj);
        ubo.texel = texel;
        ubo.params = {std::max(in.ambientOcclusion.radius, 0.05f),
                      std::max(in.ambientOcclusion.bias, 0.0f),
                      std::clamp(in.ambientOcclusion.intensity, 0.0f, 4.0f), 16.0f};
        const PassTexture depthTex[1] = {{inputs.sceneDepth, true}};
        runPass(cmd, m_ssao, view->ao, w, h, depthTex, 1, &ubo, sizeof(ubo));
        BlurUBO blur{};
        blur.texel = texel;
        const PassTexture aoTex[1] = {{view->ao, true}};
        runPass(cmd, m_ssaoBlur, view->aoBlur, w, h, aoTex, 1, &blur, sizeof(blur));
        aoTexture = view->aoBlur;
    }

    RHI::Texture* fogLightTexture = nullptr;
    const PostFogLight& fogLight = inputs.fogLight;
    const u32 fogW = (w + 1) / 2;
    const u32 fogH = (h + 1) / 2;
    if (inputs.weather.fog && fogLight.strength > 0.0f && m_fogLight && ensure(view->fogLight, fogW, fogH, kHdr)) {
        CF_GPU_SCOPE(cmd, "Post::fogLight");
        const PostWeather& wx = inputs.weather;
        FogLightUBO ubo{};
        std::memcpy(ubo.invViewProj, invViewProj.data(), sizeof(ubo.invViewProj));
        std::memcpy(ubo.view, inputs.view.data(), sizeof(ubo.view));
        for (u32 i = 0; i < 4; ++i) std::memcpy(ubo.sunVP[i], fogLight.sunVP[i].data(), sizeof(ubo.sunVP[i]));
        for (u32 i = 0; i < 2; ++i) std::memcpy(ubo.lampVP[i], fogLight.lampVP[i].data(), sizeof(ubo.lampVP[i]));
        ubo.sunSplits = {fogLight.cascadeEnds[0], fogLight.cascadeEnds[1], fogLight.cascadeEnds[2],
                         fogLight.sunShadow ? static_cast<f32>(fogLight.cascades) : 0.0f};
        ubo.camera = {inputs.cameraPos.x, inputs.cameraPos.y, inputs.cameraPos.z, 0.0f};
        ubo.fog = {wx.fogDensity, wx.fogHeightFalloff, wx.fogBaseHeight, wx.fogStart};
        ubo.params = {fogLight.strength, fogLight.distance, fogLight.forward, wx.fogMaxOpacity};
        ubo.sunDir = {wx.sunDirection.x, wx.sunDirection.y, wx.sunDirection.z, 0.0f};
        ubo.sunColor = {fogLight.sunColor.x, fogLight.sunColor.y, fogLight.sunColor.z, 0.0f};
        ubo.counts = {static_cast<f32>(fogLight.spotCount), static_cast<f32>(fogLight.areaCount), 0.0f, 0.0f};
        std::copy_n(fogLight.spotPosition, PostFogLight::kMaxLamps, ubo.spotPosition);
        std::copy_n(fogLight.spotDirection, PostFogLight::kMaxLamps, ubo.spotDirection);
        std::copy_n(fogLight.spotColor, PostFogLight::kMaxLamps, ubo.spotColor);
        std::copy_n(fogLight.areaCentre, PostFogLight::kMaxLamps, ubo.areaCentre);
        std::copy_n(fogLight.areaRight, PostFogLight::kMaxLamps, ubo.areaRight);
        std::copy_n(fogLight.areaUp, PostFogLight::kMaxLamps, ubo.areaUp);
        std::copy_n(fogLight.areaColor, PostFogLight::kMaxLamps, ubo.areaColor);
        auto shadow = [&](RHI::Texture* map) { return PassTexture{map ? map : source, true}; };
        const PassTexture tex[4] = {{inputs.sceneDepth, true},
                                    shadow(fogLight.sunShadow),
                                    shadow(fogLight.lampShadow[0]),
                                    shadow(fogLight.lampShadow[1])};
        runPass(cmd, m_fogLight, view->fogLight, fogW, fogH, tex, 4, &ubo, sizeof(ubo));
        fogLightTexture = view->fogLight;
    }

    RHI::Texture* adaptedTexture = nullptr;
    if (on && in.autoExposure.enabled && m_luminance && m_adapt) {
        CF_GPU_SCOPE(cmd, "Post::autoExposure");
        if (!view->luminance) {
            view->luminanceMips = 1;
            for (u32 s = kLuminanceSize; s > 1; s >>= 1) ++view->luminanceMips;
            view->luminance = createTarget(kLuminanceSize, kLuminanceSize, kR16F, view->luminanceMips);
        }
        ensure(view->adapted[0], 1, 1, kR16F);
        ensure(view->adapted[1], 1, 1, kR16F);
        if (view->luminance && view->adapted[0] && view->adapted[1]) {
            const PassTexture lumIn[1] = {{source, false}};
            runPass(cmd, m_luminance, view->luminance, kLuminanceSize, kLuminanceSize, lumIn, 1,
                    nullptr, 0);
            cmd->generateMipmaps(view->luminance);
            const f32 speed = std::max(in.autoExposure.adaptationSpeed, 0.01f);
            const f32 blend = view->adaptedValid
                ? 1.0f - std::exp(-std::clamp(inputs.deltaTime, 0.0f, 0.25f) * speed)
                : 1.0f;
            AdaptUBO ubo{};
            ubo.params = {blend, static_cast<f32>(view->luminanceMips - 1), -12.0f, 12.0f};
            const u32 writeIndex = view->adaptedIndex ^ 1u;
            const PassTexture adaptIn[2] = {{view->luminance, false},
                                            {view->adapted[view->adaptedIndex], true}};
            runPass(cmd, m_adapt, view->adapted[writeIndex], 1, 1, adaptIn, 2, &ubo, sizeof(ubo));
            view->adaptedIndex = writeIndex;
            view->adaptedValid = true;
            adaptedTexture = view->adapted[writeIndex];
        }
    } else {
        view->adaptedValid = false;
    }

    RHI::Texture* bloomTexture = nullptr;
    if (on && in.bloom.enabled && in.bloom.intensity > 0.0f && m_bloomPrefilter && m_bloomDown &&
        m_bloomUp) {
        CF_GPU_SCOPE(cmd, "Post::bloom");
        if (view->bloom.empty()) {
            u32 bw = std::max(w / 2, 1u);
            u32 bh = std::max(h / 2, 1u);
            for (u32 level = 0; level < kMaxBloomLevels; ++level) {
                RHI::Texture* t = createTarget(bw, bh, kHdr);
                if (!t) break;
                view->bloom.push_back(t);
                view->bloomWidths.push_back(bw);
                view->bloomHeights.push_back(bh);
                if (bw <= 8 || bh <= 8) break;
                bw = std::max(bw / 2, 1u);
                bh = std::max(bh / 2, 1u);
            }
        }
        if (!view->bloom.empty()) {
            BloomUBO ubo{};
            ubo.texel = {1.0f / static_cast<f32>(w), 1.0f / static_cast<f32>(h), 0.0f, 0.0f};
            ubo.params = {std::max(in.bloom.threshold, 0.0f), 0.5f, 64.0f, 0.0f};
            const PassTexture first[1] = {{source, false}};
            runPass(cmd, m_bloomPrefilter, view->bloom[0], view->bloomWidths[0],
                    view->bloomHeights[0], first, 1, &ubo, sizeof(ubo));
            for (size_t i = 1; i < view->bloom.size(); ++i) {
                ubo.texel = {1.0f / static_cast<f32>(view->bloomWidths[i - 1]),
                             1.0f / static_cast<f32>(view->bloomHeights[i - 1]), 0.0f, 0.0f};
                const PassTexture down[1] = {{view->bloom[i - 1], false}};
                runPass(cmd, m_bloomDown, view->bloom[i], view->bloomWidths[i],
                        view->bloomHeights[i], down, 1, &ubo, sizeof(ubo));
            }
            const f32 scatter = std::clamp(in.bloom.scatter, 0.0f, 1.0f);
            for (size_t i = view->bloom.size() - 1; i > 0; --i) {
                ubo.texel = {1.0f / static_cast<f32>(view->bloomWidths[i]),
                             1.0f / static_cast<f32>(view->bloomHeights[i]), 0.0f, 0.0f};
                ubo.params = {1.0f, scatter, 0.0f, 0.0f};
                const PassTexture up[1] = {{view->bloom[i], false}};
                runPass(cmd, m_bloomUp, view->bloom[i - 1], view->bloomWidths[i - 1],
                        view->bloomHeights[i - 1], up, 1, &ubo, sizeof(ubo), true);
            }
            bloomTexture = view->bloom[0];
        }
    }

    const bool fxaa = on && in.antiAliasing.enabled && in.antiAliasing.mode == 0 && m_fxaa &&
                      ensure(view->ldr, inputs.outputWidth, inputs.outputHeight, kLdr);
    RHI::Texture* compositeTarget = fxaa ? view->ldr : inputs.output;

    {
        CF_GPU_SCOPE(cmd, "Post::composite");
        CompositeUBO ubo{};
        std::memcpy(ubo.invViewProj, invViewProj.data(), sizeof(ubo.invViewProj));
        ubo.camera = {inputs.cameraPos.x, inputs.cameraPos.y, inputs.cameraPos.z, inputs.time};
        ubo.proj = projParams(inputs.proj);
        ubo.texel = {1.0f / static_cast<f32>(w), 1.0f / static_cast<f32>(h),
                     1.0f / static_cast<f32>(inputs.outputWidth),
                     1.0f / static_cast<f32>(inputs.outputHeight)};
        const bool grading = on && in.colorGrading.enabled;
        ubo.exposure = {grading ? std::max(in.colorGrading.exposure, 0.0f) : 1.0f,
                        adaptedTexture ? 1.0f : 0.0f,
                        adaptedTexture ? in.autoExposure.compensation : 0.0f,
                        static_cast<f32>(inputs.frameIndex)};
        ubo.exposureRange = {std::max(in.autoExposure.minExposure, 0.001f),
                             std::max(in.autoExposure.maxExposure, in.autoExposure.minExposure), 0.0f,
                             0.0f};
        ubo.grading = {in.colorGrading.contrast, in.colorGrading.saturation,
                       in.colorGrading.temperature, in.colorGrading.tint};
        const ECS::PostProcessColorTones& tones = in.colorTones;
        ubo.shadows = toneOf(tones.shadowsR, tones.shadowsG, tones.shadowsB, tones.shadowsGain);
        ubo.midtones = toneOf(tones.midtonesR, tones.midtonesG, tones.midtonesB, tones.midtonesGain);
        ubo.highlights = toneOf(tones.highlightsR, tones.highlightsG, tones.highlightsB, tones.highlightsGain);
        const Lut* lut = grading ? acquireLut(inputs.lutFile) : nullptr;
        if (lut) ubo.lut = {std::clamp(in.colorLut.strength, 0.0f, 1.0f), static_cast<f32>(lut->size), 0.0f, 0.0f};
        ubo.bloom = {bloomTexture ? in.bloom.intensity : 0.0f, 0.0f, 0.0f, 0.0f};
        const bool fog = on && in.deferredFog.enabled;
        ubo.fog = {std::max(in.deferredFog.density, 0.0f), std::max(in.deferredFog.start, 0.0f),
                   std::max(in.deferredFog.end, in.deferredFog.start + 0.01f), fog ? 1.0f : 0.0f};
        ubo.fogColor = {srgbToLinear(in.deferredFog.colorR), srgbToLinear(in.deferredFog.colorG),
                        srgbToLinear(in.deferredFog.colorB), 1.0f};
        ubo.ao = {aoTexture ? 1.0f : 0.0f, 0.0f, 0.0f, 0.0f};
        ubo.lens = {(on && in.chromaticAberration.enabled) ? in.chromaticAberration.intensity : 0.0f,
                    (on && in.lensDistortion.enabled) ? in.lensDistortion.intensity : 0.0f,
                    (on && in.vignette.enabled) ? in.vignette.intensity : 0.0f,
                    in.vignette.smoothness};
        ubo.grain = {(on && in.grain.enabled) ? in.grain.intensity : 0.0f,
                     std::max(in.grain.size, 0.5f), 0.0f, 0.0f};
        const f32 sharpen = (on && usesTaa(in)) ? std::clamp(in.antiAliasing.sharpness, 0.0f, 1.0f) : 0.0f;
        ubo.flags = {fxaa ? 1.0f : 0.0f, grading ? 1.0f : 0.0f, sharpen, 0.0f};

        // Weather is a scene property, not a post effect: it applies whatever `on` says.
        const PostWeather& wx = inputs.weather;
        if (wx.fog) {
            ubo.wFogA = {wx.fogDensity, wx.fogHeightFalloff, wx.fogBaseHeight, wx.fogStart};
            // The light in the fog has the sun's glow in it, with its shadows.
            ubo.wFogB = {wx.fogMaxOpacity, wx.fogSkyBlend, fogLightTexture ? 0.0f : wx.fogSunScatter,
                         wx.fogSunExponent};
            if (fogLightTexture) {
                ubo.fogLight = {1.0f, inputs.proj(2, 2), inputs.proj(2, 3), 0.0f};
            }
            ubo.wFogColor = {wx.fogColor.x, wx.fogColor.y, wx.fogColor.z, 1.0f};
            ubo.wSunDir = {wx.sunDirection.x, wx.sunDirection.y, wx.sunDirection.z, 0.0f};
            ubo.wSunColor = {wx.sunColor.x, wx.sunColor.y, wx.sunColor.z, 0.0f};
            const bool env = wx.environment && wx.environmentExposure > 0.0f;
            ubo.wSky = {env ? wx.environmentExposure : 0.0f, wx.environmentLod, 0.0f, 0.0f};
            ubo.wHorizon = {wx.horizon.x, wx.horizon.y, wx.horizon.z, 0.0f};
        }
        if (wx.rain && wx.rainIntensity > 0.0f) {
            ubo.rainA = {std::clamp(wx.rainIntensity, 0.0f, 1.0f), std::clamp(wx.rainDropLength, 0.0f, 1.0f),
                         std::max(wx.rainFallSpeed, 0.0f), std::clamp(wx.rainSplashes, 0.0f, 1.0f)};
            ubo.rainWind = {wx.rainWind.x, wx.rainWind.y, wx.rainWind.z, 0.0f};
            ubo.rainB = {std::max(wx.rainBrightness, 0.0f), 0.0f, 0.0f, 0.0f};
            ubo.rainColor = {wx.rainColor.x, wx.rainColor.y, wx.rainColor.z, 0.0f};
        }

        if (wx.flash > 0.0f) ubo.flash = {wx.flashColor.x, wx.flashColor.y, wx.flashColor.z, wx.flash};
        if (wx.shafts > 0.0f && wx.sunAhead) ubo.shafts = {wx.shaftSun.x, wx.shaftSun.y, wx.shafts, 1.0f};

        const bool weatherEnv = wx.fog && wx.environment && wx.environmentExposure > 0.0f;
        const PassTexture tex[8] = {{source, false},
                                    {bloomTexture ? bloomTexture : source, false},
                                    {inputs.sceneDepth, true},
                                    {aoTexture ? aoTexture : source, false},
                                    {adaptedTexture ? adaptedTexture : source, true},
                                    {weatherEnv ? wx.environment : source, false},
                                    {lut ? lut->texture : m_neutralLut, false},
                                    {fogLightTexture ? fogLightTexture : source, true}};
        runPass(cmd, m_composite, compositeTarget, inputs.outputWidth, inputs.outputHeight, tex, 8,
                &ubo, sizeof(ubo));
    }

    if (fxaa) {
        CF_GPU_SCOPE(cmd, "Post::fxaa");
        FxaaUBO ubo{};
        ubo.texel = {1.0f / static_cast<f32>(inputs.outputWidth),
                     1.0f / static_cast<f32>(inputs.outputHeight), 0.0f, 0.0f};
        ubo.params = {0.75f, 0.125f, 0.0312f, 0.0f};
        const PassTexture tex[1] = {{view->ldr, false}};
        runPass(cmd, m_fxaa, inputs.output, inputs.outputWidth, inputs.outputHeight, tex, 1, &ubo,
                sizeof(ubo));
    }
}

}  // namespace Caffeine::Render
