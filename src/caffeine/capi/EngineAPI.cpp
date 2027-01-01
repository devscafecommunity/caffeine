#include "caffeine/capi/EngineAPI.h"

#include "ecs/CameraComponents.hpp"
#include "ecs/Components.hpp"
#include "ecs/Components3D.hpp"
#include "ecs/LightComponents.hpp"
#include "ecs/MeshComponents.hpp"
#include "ecs/World.hpp"
#include "animation/AnimationComponents.hpp"
#include "animation/AnimationSystem.hpp"
#include "render/VegetationLod.hpp"
#include "render/Scene2DOverlay.hpp"
#include "animation/Rig2DAsset.hpp"
#include "animation/Rig2DSystem.hpp"
#include "caffeine/animation/AnimationApi.hpp"
#include "math/Mat4.hpp"
#include "math/Quat.hpp"
#include "render/GpuSceneRenderer.hpp"
#include "render/GpuProceduralMeshes.hpp"
#include "render/GpuTextureCache.hpp"
#include "render/MaterialPreviewRenderer.hpp"
#include "rhi/RenderDevice.hpp"
#include "physics/PhysicsComponents2D.hpp"
#include "physics/PhysicsComponents3D.hpp"
#include "scene/EditorCameraMath.hpp"
#include "scene/ComponentReflection.hpp"
#include "scene/HierarchySystem.hpp"
#include "scene/NaturalFluidSystem.hpp"
#include "debug/Profiler.hpp"
#include "debug/SystemMetrics.hpp"
#include "scene/TerrainSystem.hpp"
#include "ecs/TerrainComponents.hpp"
#include "terrain/TerrainCache.hpp"
#include "terrain/TerrainBiome.hpp"
#include "scatter/TerrainScatter.hpp"
#include "caffeine/environment/NaturalFluids.hpp"
#include "scene/SceneComponents.hpp"
#include "audio/AudioService.hpp"
#include "runtime/GameSimulation.hpp"
#include "audio/AudioServiceSink.hpp"
#include "audio/WeatherAudio.hpp"
#include "audio/VolumetricComponents.hpp"
#include "audio/volumetric/SceneAudio.hpp"
#include "audio/volumetric/VolumetricAudio.hpp"
#include "assets/AssetManager.hpp"
#include "terrain/TerrainSculptor.hpp"
#include "terrain/edit/BrushPreset.hpp"
#include "terrain/edit/BrushStamps.hpp"
#include "terrain/edit/TerrainStroke.hpp"
#include "terrain/TerrainGpuTextures.hpp"
#include "terrain/paint/TerrainAutoLayer.hpp"
#include "terrain/vegetation/VegetationStroke.hpp"
#ifdef CF_HAS_SDL3
#include "render/TerrainVegetationGpu.hpp"
#endif
#include "terrain/paint/TerrainMaskPaint.hpp"
#include "terrain/spline/TerrainSpline.hpp"
#include "terrain/paint/TerrainPaintStroke.hpp"
#include "terrain/paint/TerrainPalette.hpp"
#include "assets/MaterialCache.hpp"
#include "micromesh/Micromesh.hpp"
#include "assets/MaterialFile.hpp"
#include "assets/MaterialPresets.hpp"
#include "assets/MeshCache.hpp"
#include "assets/TextureMapGenerator.hpp"

#include "caffeine/photon/PhotonBake.hpp"

#include <stb/stb_image.h>

#include <SDL3/SDL.h>

#include <algorithm>
#include <chrono>
#include <cctype>
#include <cstdlib>
#include <cstring>
#include <functional>
#include <cmath>
#include <limits>
#include <memory>
#include <string>
#include <vector>
#include "script/ScriptTypes.hpp"
#ifdef CF_HAS_DRYAD
#include "script/DryadHost.hpp"
#endif
#include "scene/EditorContext.hpp"
#include "scene/EditorSceneSerializer.hpp"

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <new>
#include <string>
#include <vector>

struct AssetEntry {
    std::string name;
    std::string relativePath;
    std::string kind;
    uint64_t sizeBytes = 0;
    bool isDirectory = false;
};

std::string assetKind(const std::filesystem::path& path, bool isDirectory) {
    return Caffeine::Assets::AssetManager::classify(path.generic_string(), isDirectory);
}

struct CaffeineSession {
    Caffeine::ECS::World world;
    // Decides what a path in a component or a generator node refers to (see caffeine_session_asset_reference).
    Caffeine::Assets::AssetManager assetManager{nullptr, ""};
    // Terrain editing strokes: the open one, and the finished ones kept for undo within a memory budget.
    struct TerrainStrokeSlot {
        std::unique_ptr<Caffeine::Terrain::TerrainStroke> stroke;
        // A paint stroke (terrain layers) lives in the same slot: only one stroke is open at a time.
        std::unique_ptr<Caffeine::Terrain::TerrainPaintStroke> paint;
        std::unique_ptr<Caffeine::Terrain::VegetationStroke> veg;
        // A painted mask stroke lives in the same slot too.
        std::unique_ptr<Caffeine::Terrain::TerrainMaskStroke> mask;
        float vegRadius = 0.0f;  // the brush's reach, to mark the chunks a point changes
        CaffeineEntity entity = 0;
        const Caffeine::Terrain::TerrainHeightmap* heightmap = nullptr;  // to notice a terrain that was replaced
        const Caffeine::Terrain::TerrainLayerMap* layers = nullptr;
    } terrainStroke;
    // What a record undoes: a height stroke, a layer stroke, or an edit of the palette (with the renumbering of the
    // layer map it caused, when there was one).
    struct TerrainStrokeRecord {
        enum class Kind { Height, Layers, Palette, Vegetation, Mask, Spline };
        CaffeineEntity entity = 0;
        Kind kind = Kind::Height;
        Caffeine::Terrain::StrokeRecord record;
        Caffeine::Terrain::LayerStrokeRecord layerRecord;
        Caffeine::Terrain::VegetationRecord vegRecord;
        Caffeine::Terrain::MaskRecord maskRecord;
        Caffeine::Terrain::SplineRecord splineRecord;
        std::string paletteBefore, paletteAfter;
        size_t bytes() const {
            return record.bytes() + layerRecord.bytes() + vegRecord.bytes() + maskRecord.bytes() + splineRecord.bytes() + paletteBefore.size() + paletteAfter.size();
        }
    };
    std::unordered_map<uint32_t, TerrainStrokeRecord> terrainRecords;
    std::vector<uint32_t> terrainRecordOrder;
    uint32_t nextTerrainRecord = 1;
    // Manual instances per species uid, recounted when the vegetation's revision moves (read by the species list).
    std::unordered_map<uint32_t, uint32_t> vegManualCounts;
    uint32_t vegCountRevision = 0;
    CaffeineEntity vegCountEntity = 0;
    // Texels per palette layer, recomputed when the terrain's layer revision moves (read by the palette list).
    std::vector<uint32_t> layerUsage;
    uint32_t layerUsageRevision = 0;
    CaffeineEntity layerUsageEntity = 0;
    size_t terrainRecordBytes = 0;
    static constexpr size_t kTerrainRecordBudget = 512ull * 1024 * 1024;
    Caffeine::Editor::EditorContext context;
    std::string scenePath;
    float lastDelta = 0.0f;
    uint64_t frameIndex = 0;
    // Frames advance the simulation (clouds, weather, wind, sound) only while this is set; see caffeine_session_set_simulating.
    bool simulating = true;
    // The game is running (Doppio's Play): its view advances the clock and the editor view stands still.
    bool gameRunning = false;
    // Seconds the running game has advanced that no picture has shown yet: the first frame any view draws after a
    // game tick takes them as its clock step (clouds, wind, water, sound), so the simulation follows whichever view is
    // visible and is never counted twice when several are.
    float pendingClockStep = 0.0f;
    std::unique_ptr<Caffeine::Runtime::GameSimulation> game;
    // Animation (PhaseShift, 2D rigs, skinned poses) advances with the session tick while the scene simulates.
    Caffeine::Animation::AnimationSystem animation;

    std::unique_ptr<Caffeine::RHI::RenderDevice> renderDevice;
#ifdef CF_HAS_SDL3
    // Draws sprites and 2D rigs over the scene. Declared after renderDevice, so it is released first.
    std::unique_ptr<Caffeine::Render::Scene2DOverlay> rigOverlay;
#endif
    std::unique_ptr<Caffeine::Render::GpuSceneRenderer> sceneRenderer;
    std::unique_ptr<Caffeine::Render::MaterialPreviewRenderer> materialPreview;

    // The weather's sound: opened the first time a scene asks for it (`Weather` > `Audio Enabled`). Thunder that
    // has arrived waits in `thunderQueue` for caffeine_session_poll_thunder; the sound reads the same events.
    std::unique_ptr<Caffeine::Audio::AudioService> audio;
    std::unique_ptr<Caffeine::Audio::AudioServiceSink> audioSink;
    std::unique_ptr<Caffeine::Audio::WeatherAudio> weatherAudio;
    bool audioTried = false;
    std::unique_ptr<Caffeine::Audio::NullAudioSink> nullSink;
    bool weatherAudioSilent = false;
    std::unique_ptr<Caffeine::Audio::VolumetricAudio> volumetric;
    std::unique_ptr<Caffeine::Audio::SceneAudio> volumetricScene;
    bool volumetricOutput = false;
    int32_t volumetricDevice = -1;
    std::chrono::steady_clock::time_point volumetricLastSync = std::chrono::steady_clock::now();
    std::vector<Caffeine::Scene::ThunderEvent> thunderQueue;
    Caffeine::RHI::Texture* colorTarget = nullptr;
    uint32_t renderWidth = 0;
    uint32_t renderHeight = 0;
    CaffeineCamera camera{0.65f, 0.35f, 10.0f, {0.0f, 0.0f, 0.0f}};
    bool cameraInitialized = false;
    CaffeineViewportSettings viewportSettings{1, 1, 1.5f, 0};
    std::string assetRoot;
    std::vector<AssetEntry> assets;

    // Async CPU readback: submit a download copy and poll its fence instead of
    // blocking the UI thread in SDL_WaitForGPUIdle.
    SDL_GPUTransferBuffer* readbackTransfer = nullptr;
    SDL_GPUFence* readbackFence = nullptr;
    uint32_t readbackCapacity = 0;
    uint32_t readbackWidth = 0;
    uint32_t readbackHeight = 0;
    bool readbackPending = false;

    // Extra render views, drawn from a scene camera instead of the editor's: 0 = the game (the active camera),
    // 1 = the camera preview (a chosen camera). Each keeps its own target and readback; while one renders, its slot
    // is swapped into the fields above (`ViewScope`), so the whole begin/poll machinery serves every view.
    struct ViewSlot {
        Caffeine::RHI::Texture* colorTarget = nullptr;
        uint32_t renderWidth = 0;
        uint32_t renderHeight = 0;
        SDL_GPUTransferBuffer* readbackTransfer = nullptr;
        SDL_GPUFence* readbackFence = nullptr;
        uint32_t readbackCapacity = 0;
        uint32_t readbackWidth = 0;
        uint32_t readbackHeight = 0;
        bool readbackPending = false;
    };
    ViewSlot views[2];
    int32_t activeView = -1;  // -1: the editor camera
    uint32_t previewCamera = UINT32_MAX;  // the entity of the camera preview; none: the active camera

    // Any frame (the editor's or a scene view's) whose readback is still in flight: releasing the device's upload
    // buffers while one is would free memory its commands still read.
    bool anyFramePending() const { return readbackPending || views[0].readbackPending || views[1].readbackPending; }

    void swapView(ViewSlot& v) {
        std::swap(colorTarget, v.colorTarget);
        std::swap(renderWidth, v.renderWidth);
        std::swap(renderHeight, v.renderHeight);
        std::swap(readbackTransfer, v.readbackTransfer);
        std::swap(readbackFence, v.readbackFence);
        std::swap(readbackCapacity, v.readbackCapacity);
        std::swap(readbackWidth, v.readbackWidth);
        std::swap(readbackHeight, v.readbackHeight);
        std::swap(readbackPending, v.readbackPending);
    }

    // Material preview readback, separate from the viewport fence.
    SDL_GPUTransferBuffer* previewTransfer = nullptr;
    SDL_GPUFence* previewFence = nullptr;
    uint32_t previewSize = 0;
    Caffeine::Render::MaterialPreviewSettings previewLight; // sun/shadow state only
    bool previewPending = false;

    void releasePreviewReadbackFence() {
        if (previewFence && renderDevice) {
            SDL_ReleaseGPUFence(renderDevice->nativeDevice(), previewFence);
        }
        previewFence = nullptr;
    }

    void releasePreviewReadback() {
        releasePreviewReadbackFence();
        if (previewTransfer && renderDevice) {
            SDL_ReleaseGPUTransferBuffer(renderDevice->nativeDevice(), previewTransfer);
        }
        previewTransfer = nullptr;
        previewSize = 0;
        previewPending = false;
    }

    void scanAssets() {
        assets.clear();
        if (assetRoot.empty()) return;
        std::error_code ec;
        if (!std::filesystem::exists(assetRoot, ec) ||
            !std::filesystem::is_directory(assetRoot, ec)) {
            return;
        }
        auto iterator = std::filesystem::recursive_directory_iterator(
            assetRoot, std::filesystem::directory_options::skip_permission_denied, ec);
        const auto end = std::filesystem::recursive_directory_iterator();
        for (; !ec && iterator != end && assets.size() < 2000; ++iterator) {
            if (iterator.depth() > 4) {
                iterator.disable_recursion_pending();
                continue;
            }
            const std::filesystem::path path = iterator->path();
            const std::string name = path.filename().string();
            if (name.empty() || name[0] == '.') {
                if (iterator->is_directory(ec)) iterator.disable_recursion_pending();
                continue;
            }
            const bool directory = iterator->is_directory(ec);
            AssetEntry entry;
            entry.name = name;
            entry.relativePath = std::filesystem::relative(path, assetRoot, ec).generic_string();
            if (ec) {
                ec.clear();
                entry.relativePath = path.filename().generic_string();
            }
            entry.kind = assetKind(path, directory);
            entry.sizeBytes = directory ? 0 : iterator->file_size(ec);
            entry.isDirectory = directory;
            assets.push_back(std::move(entry));
        }
        std::sort(assets.begin(), assets.end(), [](const AssetEntry& a, const AssetEntry& b) {
            return a.relativePath < b.relativePath;
        });
    }

    ~CaffeineSession() {
        releasePreviewReadback();
        releaseReadback();
        // The extra views' targets and readbacks: swapped in one at a time so the same release code serves them.
        for (ViewSlot& slot : views) {
            swapView(slot);
            releaseReadback();
            if (renderDevice && colorTarget) renderDevice->destroyTexture(colorTarget);
            colorTarget = nullptr;
            swapView(slot);
        }
        shutdownRender();
    }

    void releaseReadbackFence() {
        if (readbackFence && renderDevice) {
            SDL_ReleaseGPUFence(renderDevice->nativeDevice(), readbackFence);
        }
        readbackFence = nullptr;
    }

    void releaseReadback() {
        if (!renderDevice) {
            readbackTransfer = nullptr;
            readbackFence = nullptr;
            readbackPending = false;
            readbackCapacity = 0;
            return;
        }
        releaseReadbackFence();
        if (readbackTransfer) {
            SDL_ReleaseGPUTransferBuffer(renderDevice->nativeDevice(), readbackTransfer);
            readbackTransfer = nullptr;
        }
        readbackPending = false;
        readbackCapacity = 0;
        readbackWidth = 0;
        readbackHeight = 0;
    }

    void shutdownRender() {
#ifdef CF_HAS_SDL3
        // The rig overlay owns pipelines on the device, so it goes before the device can be destroyed below.
        rigOverlay.reset();
#endif
        if (materialPreview) {
            materialPreview->shutdown();
            materialPreview.reset();
        }
        if (sceneRenderer) sceneRenderer->shutdown();
        // The texture cache and the procedural/imported meshes are process-wide. The device
        // below is leaked on purpose, so a later session would otherwise inherit their handles
        // (white texture, shadow-map users, mesh buffers) from a device it does not own.
        if (renderDevice) {
            Caffeine::Render::GpuTextureCache::instance().releaseAll(renderDevice.get());
            Caffeine::Render::GpuProceduralMeshes::releaseGpuResources(renderDevice.get());
            Caffeine::Assets::MeshCache::getInstance().releaseGpuResources(renderDevice.get());
            // The terrain cache too: it keeps the device it last used and its meshes' buffers, and a later session that
            // rebuilt a terrain would free them through a device that is gone.
            Caffeine::Terrain::TerrainCache::instance().releaseGpuResources(renderDevice.get());
        }
        if (renderDevice && colorTarget) renderDevice->destroyTexture(colorTarget);
        colorTarget = nullptr;
        renderWidth = 0;
        renderHeight = 0;
        sceneRenderer.reset();
        // SDL_DestroyGPUDevice unloads Vulkan entry points that other GPU
        // stacks in the host (wgpu/Iced) may still hold. The device is tiny
        // and an editor owns one session, so let the process reclaim it.
        // Headless test harnesses create dozens of short-lived sessions; leaking
        // a device per test exhausts the driver and later render_begin calls
        // fail, so they opt into destroying it.
        static const bool destroyDevice =
            std::getenv("CAFFEINE_CAPI_DESTROY_DEVICE") != nullptr;
        if (renderDevice) {
            if (destroyDevice) {
                renderDevice.reset();
            } else {
                renderDevice.release();
            }
        }
    }

    bool ensureRender(uint32_t width, uint32_t height) {
        if (!renderDevice) {
            if (!SDL_InitSubSystem(SDL_INIT_VIDEO)) return false;
            renderDevice = std::make_unique<Caffeine::RHI::RenderDevice>();
            Caffeine::RHI::RenderConfig config;
            config.width = width;
            config.height = height;
            if (!renderDevice->initOffscreen(config)) {
                renderDevice.reset();
                return false;
            }
            sceneRenderer = std::make_unique<Caffeine::Render::GpuSceneRenderer>();
            if (!sceneRenderer->init(renderDevice.get())) {
                sceneRenderer.reset();
                renderDevice->shutdown();
                renderDevice.reset();
                return false;
            }
        }
        if (renderWidth != width || renderHeight != height || !colorTarget) {
            if (colorTarget) renderDevice->destroyTexture(colorTarget);
            Caffeine::RHI::TextureDesc desc;
            desc.width = width;
            desc.height = height;
            desc.format = Caffeine::RHI::TextureFormat::R8G8B8A8_UNORM;
            desc.usage = Caffeine::RHI::TextureUsage::Sampler |
                         Caffeine::RHI::TextureUsage::ColorTarget;
            colorTarget = renderDevice->createTexture(desc);
            renderWidth = width;
            renderHeight = height;
            if (!colorTarget) return false;
        }
        return true;
    }
};

namespace {

namespace Refl = Caffeine::Scene::Reflection;
using ComponentDesc = Refl::ComponentDesc;
using FieldDesc = Refl::FieldDesc;

const std::vector<ComponentDesc>& componentRegistry() { return Refl::registry(); }
const ComponentDesc* componentTypeById(uint32_t id) { return Refl::findById(id); }

std::vector<const ComponentDesc*> presentComponents(CaffeineSession& session,
                                                    Caffeine::ECS::Entity entity) {
    return Refl::presentComponents(session.world, entity);
}

void toC(const Refl::FieldValue& from, CaffeineFieldValue& to) {
    std::memset(&to, 0, sizeof(to));
    to.kind = static_cast<CaffeineFieldKind>(from.kind);
    for (int i = 0; i < 4; ++i) to.vec[i] = from.vec[i];
    to.integer = from.integer;
    to.boolean = from.boolean;
    std::memcpy(to.text, from.text, sizeof(to.text));
}

void fromC(const CaffeineFieldValue& from, Refl::FieldValue& to) {
    to = Refl::FieldValue{};
    to.kind = static_cast<Refl::FieldKind>(from.kind);
    for (int i = 0; i < 4; ++i) to.vec[i] = from.vec[i];
    to.integer = from.integer;
    to.boolean = from.boolean;
    std::memcpy(to.text, from.text, sizeof(to.text));
}

void copyText(char* destination, size_t size, const char* text) {
    if (!destination || size == 0) return;
    std::strncpy(destination, text ? text : "", size - 1);
    destination[size - 1] = '\0';
}

std::string joinOptions(const std::vector<const char*>& options) {
    std::string joined;
    for (size_t i = 0; i < options.size(); ++i) {
        if (i) joined += '|';
        joined += options[i];
    }
    return joined;
}

void writeMaterial(const Caffeine::Assets::MaterialSurface& source, CaffeineMaterial& out) {
    std::memset(&out, 0, sizeof(out));
    copyText(out.name, sizeof(out.name), source.name.c_str());
    out.albedo[0] = source.albedo.x;
    out.albedo[1] = source.albedo.y;
    out.albedo[2] = source.albedo.z;
    out.albedo[3] = source.albedo.w;
    out.metallic = source.metallic;
    out.roughness = source.roughness;
    out.reflectance = source.reflectance;
    out.emission[0] = source.emission.x;
    out.emission[1] = source.emission.y;
    out.emission[2] = source.emission.z;
    out.emission_strength = source.emissionStrength;
    copyText(out.albedo_map, sizeof(out.albedo_map), source.albedoMap.c_str());
    copyText(out.normal_map, sizeof(out.normal_map), source.normalMap.c_str());
    copyText(out.orm_map, sizeof(out.orm_map), source.ormMap.c_str());
    copyText(out.emission_map, sizeof(out.emission_map), source.emissionMap.c_str());
    out.uv_tiling[0] = source.uvTiling.x;
    out.uv_tiling[1] = source.uvTiling.y;
    out.uv_offset[0] = source.uvOffset.x;
    out.uv_offset[1] = source.uvOffset.y;
    out.normal_strength = source.normalStrength;
    out.normal_directx = source.normalDirectX ? 1 : 0;
    out.ao_strength = source.aoStrength;
    out.alpha_mode = static_cast<int>(source.alphaMode);
    out.alpha_cutoff = source.alphaCutoff;
    out.transmission = source.transmission;
    out.ior = source.ior;
    out.clearcoat = source.clearcoat;
    out.clearcoat_roughness = source.clearcoatRoughness;
    out.sheen_color[0] = source.sheenColor.x;
    out.sheen_color[1] = source.sheenColor.y;
    out.sheen_color[2] = source.sheenColor.z;
    out.sheen_roughness = source.sheenRoughness;
    out.wind_strength = source.windStrength;
    out.wind_speed = source.windSpeed;
    out.wind_flutter = source.windFlutter;
    out.translucency = source.translucency;
    out.mod_tint[0] = source.modTint.x;
    out.mod_tint[1] = source.modTint.y;
    out.mod_tint[2] = source.modTint.z;
    out.mod_wetness = source.modWetness;
    out.mod_snow = source.modSnow;
    out.mod_age = source.modAge;
    out.iridescence = source.iridescence;
    out.iridescence_thickness = source.iridescenceThickness;
    out.iridescence_ior = source.iridescenceIor;
    out.reflection = source.reflection;
    out.reflection_budget = source.reflectionBudget;
    out.reflection_performance = source.reflectionPerformance;
    out.reflection_quality = source.reflectionQuality;
    out.reflection_planar = source.reflectionPlanar;
    out.ssr_resolution = source.ssrResolution;
    out.ssr_max_steps = source.ssrMaxSteps;
    out.ssr_temporal = source.ssrTemporalFrames;
    out.ssr_distance = source.ssrDistance;
    out.ssr_samples = source.ssrSamples;
    out.ssr_denoise = source.ssrDenoise;
    out.ssr_probe_blend = source.ssrProbeBlend;
    out.ssr_bounces = source.ssrBounces;
    out.height_scale = source.heightScale;
    out.parallax_steps = source.parallaxSteps;
    out.displacement_mode = source.displacementMode;
    out.displacement_scale = source.displacementScale;
    out.mesh_subdivisions = source.meshSubdivisions;
    out.uv_object_scale = source.uvObjectScale ? 1 : 0;
}

Caffeine::Assets::MaterialSurface readMaterial(const CaffeineMaterial& source) {
    Caffeine::Assets::MaterialSurface out;
    out.name = source.name;
    out.albedo = Caffeine::Vec4(source.albedo[0], source.albedo[1], source.albedo[2],
                                source.albedo[3]);
    out.metallic = source.metallic;
    out.roughness = source.roughness;
    out.reflectance = source.reflectance;
    out.emission = Caffeine::Vec3(source.emission[0], source.emission[1], source.emission[2]);
    out.emissionStrength = source.emission_strength;
    out.albedoMap = source.albedo_map;
    out.normalMap = source.normal_map;
    out.ormMap = source.orm_map;
    out.emissionMap = source.emission_map;
    out.uvTiling = Caffeine::Vec2(source.uv_tiling[0], source.uv_tiling[1]);
    out.uvOffset = Caffeine::Vec2(source.uv_offset[0], source.uv_offset[1]);
    out.normalStrength = source.normal_strength;
    out.normalDirectX = source.normal_directx != 0;
    out.aoStrength = source.ao_strength;
    out.alphaMode = static_cast<Caffeine::Assets::MaterialAlphaMode>(
        std::clamp(source.alpha_mode, 0, 2));
    out.alphaCutoff = source.alpha_cutoff;
    out.transmission = source.transmission;
    out.ior = source.ior;
    out.clearcoat = source.clearcoat;
    out.clearcoatRoughness = source.clearcoat_roughness;
    out.sheenColor = Caffeine::Vec3(source.sheen_color[0], source.sheen_color[1],
                                    source.sheen_color[2]);
    out.sheenRoughness = source.sheen_roughness;
    out.windStrength = source.wind_strength;
    out.windSpeed = source.wind_speed;
    out.windFlutter = source.wind_flutter;
    out.translucency = source.translucency;
    out.modTint = Caffeine::Vec3(source.mod_tint[0], source.mod_tint[1], source.mod_tint[2]);
    out.modWetness = source.mod_wetness;
    out.modSnow = source.mod_snow;
    out.modAge = source.mod_age;
    out.iridescence = source.iridescence;
    out.iridescenceThickness = source.iridescence_thickness;
    out.iridescenceIor = source.iridescence_ior;
    out.reflection = source.reflection;
    out.reflectionBudget = static_cast<Caffeine::u8>(std::clamp(source.reflection_budget, 0, 3));
    out.reflectionPerformance = source.reflection_performance ? 1 : 0;
    out.reflectionQuality = source.reflection_quality ? 1 : 0;
    out.reflectionPlanar = source.reflection_planar ? 1 : 0;
    out.ssrResolution = source.ssr_resolution;
    out.ssrMaxSteps = source.ssr_max_steps;
    out.ssrTemporalFrames = source.ssr_temporal;
    out.ssrDistance = source.ssr_distance;
    out.ssrSamples = source.ssr_samples;
    out.ssrDenoise = source.ssr_denoise;
    out.ssrProbeBlend = source.ssr_probe_blend;
    out.ssrBounces = source.ssr_bounces;
    out.heightScale = source.height_scale;
    out.parallaxSteps = source.parallax_steps;
    out.displacementMode = static_cast<Caffeine::u8>(source.displacement_mode ? 1 : 0);
    out.displacementScale = source.displacement_scale;
    out.meshSubdivisions = static_cast<Caffeine::u8>(std::clamp(source.mesh_subdivisions, 1, 9));
    out.uvObjectScale = source.uv_object_scale ? 1 : 0;
    Caffeine::Assets::sanitizeMaterialSurface(out);
    out.valid = true;
    return out;
}

/// Converts an asset-root-relative path to the project-relative form stored in
/// `.mat` files and scene components. Absolute paths are returned unchanged.
std::string assetToProjectPath(const CaffeineSession& session, const std::string& path) {
    if (path.empty()) return {};
    std::filesystem::path input(path);
    if (input.is_absolute()) return input.generic_string();
    if (!session.assetRoot.empty() && !session.context.projectRootPath.empty()) {
        std::error_code ec;
        const std::filesystem::path root(session.context.projectRootPath);
        const std::filesystem::path assets(session.assetRoot);
        const std::filesystem::path relativeRoot = std::filesystem::relative(assets, root, ec);
        if (!ec && !relativeRoot.empty()) {
            return (relativeRoot / input).lexically_normal().generic_string();
        }
    }
    return input.lexically_normal().generic_string();
}


/// The child of `dir` named `name` ignoring case (`Assets` for "assets"); empty when there is none.
std::filesystem::path existingDirIgnoringCase(const std::filesystem::path& dir,
                                              const std::string& name) {
    std::error_code ec;
    const std::filesystem::path exact = dir / name;
    if (std::filesystem::is_directory(exact, ec)) return exact;
    for (const auto& entry : std::filesystem::directory_iterator(dir, ec)) {
        if (ec) break;
        if (!entry.is_directory(ec)) continue;
        std::string candidate = entry.path().filename().string();
        if (candidate.size() != name.size()) continue;
        bool same = true;
        for (size_t i = 0; i < name.size(); ++i) {
            if (std::tolower(static_cast<unsigned char>(candidate[i])) !=
                std::tolower(static_cast<unsigned char>(name[i]))) {
                same = false;
                break;
            }
        }
        if (same) return entry.path();
    }
    return {};
}

/// The project a scene file belongs to: the nearest folder above it (up to four levels) holding a
/// `project.caffeine`; else the folder above a `scenes` / `Scenes` folder; else the scene's own folder.
std::filesystem::path projectRootForScene(const std::filesystem::path& sceneFile) {
    std::error_code ec;
    const std::filesystem::path parent = sceneFile.parent_path();
    std::filesystem::path probe = parent;
    for (int level = 0; level < 4 && !probe.empty(); ++level) {
        if (std::filesystem::exists(probe / "project.caffeine", ec)) return probe;
        const std::filesystem::path up = probe.parent_path();
        if (up == probe) break;
        probe = up;
    }
    std::string folder = parent.filename().string();
    std::transform(folder.begin(), folder.end(), folder.begin(),
                   [](unsigned char c) { return static_cast<char>(std::tolower(c)); });
    if (folder == "scenes" && parent.has_parent_path()) return parent.parent_path();
    return parent;
}
}  // namespace

namespace {

CaffeineSession* asSession(CaffeineSession* session) {
    return session;
}

const CaffeineSession* asSession(const CaffeineSession* session) {
    return session;
}

Caffeine::ECS::Entity entityOf(CaffeineSession& session, CaffeineEntity id) {
    return Caffeine::ECS::Entity(id, &session.world);
}

bool entityAlive(CaffeineSession& session, CaffeineEntity id) {
    const Caffeine::ECS::Entity entity = entityOf(session, id);
    return entity.isValid() && session.world.isEntityAlive(entity);
}

constexpr float kPi = 3.14159265358979323846f;
constexpr float kDegToRad = kPi / 180.0f;
constexpr float kRadToDeg = 180.0f / kPi;

// An entity can carry the legacy `Transform` and/or the split `Position3D` / `Rotation3D` /
// `Scale3D` components (scenes saved by older editors have both). The renderer and the
// hierarchy system build the world matrix from the split components whenever `Position3D`
// exists (see Scene::localMatrix), so reads must report those values and writes must reach
// every component that is present, or an edit would be invisible: the Inspector and gizmos
// would show the new number while the object keeps rendering with the old one.
bool prefersSplitComponents(CaffeineSession& session, Caffeine::ECS::Entity entity) {
    return session.world.has<Caffeine::ECS::Position3D>(entity);
}

bool readRotation(CaffeineSession& session, Caffeine::ECS::Entity entity,
                  CaffeineVec3* out) {
    const bool split = prefersSplitComponents(session, entity);
    if (split) {
        if (const auto* rotation = session.world.get<Caffeine::ECS::Rotation3D>(entity)) {
            const Caffeine::Vec3 euler =
                Caffeine::Quat(rotation->quaternion.x, rotation->quaternion.y,
                               rotation->quaternion.z, rotation->quaternion.w)
                    .normalized()
                    .toEuler();
            out->x = euler.x * kRadToDeg;
            out->y = euler.y * kRadToDeg;
            out->z = euler.z * kRadToDeg;
            return true;
        }
    }
    if (const auto* transform = session.world.get<Caffeine::ECS::Transform>(entity)) {
        out->x = transform->rotation.x;
        out->y = transform->rotation.y;
        out->z = transform->rotation.z;
        return true;
    }
    if (const auto* rotation = session.world.get<Caffeine::ECS::Rotation3D>(entity)) {
        const Caffeine::Vec3 euler =
            Caffeine::Quat(rotation->quaternion.x, rotation->quaternion.y,
                           rotation->quaternion.z, rotation->quaternion.w)
                .normalized()
                .toEuler();
        out->x = euler.x * kRadToDeg;
        out->y = euler.y * kRadToDeg;
        out->z = euler.z * kRadToDeg;
        return true;
    }
    return false;
}

bool readScale(CaffeineSession& session, Caffeine::ECS::Entity entity,
               CaffeineVec3* out) {
    if (prefersSplitComponents(session, entity)) {
        if (const auto* scale = session.world.get<Caffeine::ECS::Scale3D>(entity)) {
            out->x = scale->scale.x;
            out->y = scale->scale.y;
            out->z = scale->scale.z;
            return true;
        }
    }
    if (const auto* transform = session.world.get<Caffeine::ECS::Transform>(entity)) {
        out->x = transform->scale.x;
        out->y = transform->scale.y;
        out->z = transform->scale.z;
        return true;
    }
    if (const auto* scale = session.world.get<Caffeine::ECS::Scale3D>(entity)) {
        out->x = scale->scale.x;
        out->y = scale->scale.y;
        out->z = scale->scale.z;
        return true;
    }
    return false;
}

void writeRotation(CaffeineSession& session, Caffeine::ECS::Entity entity,
                   CaffeineVec3 euler) {
    bool written = false;
    if (auto* transform = session.world.get<Caffeine::ECS::Transform>(entity)) {
        transform->rotation = Caffeine::Vec3(euler.x, euler.y, euler.z);
        written = true;
    }
    const Caffeine::Quat quat =
        Caffeine::Quat::fromEuler(euler.x * kDegToRad, euler.y * kDegToRad,
                                  euler.z * kDegToRad)
            .normalized();
    const Caffeine::Vec4 packed(quat.x, quat.y, quat.z, quat.w);
    if (auto* rotation = session.world.get<Caffeine::ECS::Rotation3D>(entity)) {
        rotation->quaternion = packed;
        written = true;
    } else if (session.world.has<Caffeine::ECS::Position3D>(entity)) {
        // The renderer ignores Transform.rotation for split entities: give it a Rotation3D.
        session.world.add<Caffeine::ECS::Rotation3D>(entity).quaternion = packed;
        written = true;
    }
    if (!written) {
        auto& transform = session.world.add<Caffeine::ECS::Transform>(entity);
        transform.rotation = Caffeine::Vec3(euler.x, euler.y, euler.z);
    }
}

void writeScale(CaffeineSession& session, Caffeine::ECS::Entity entity,
                CaffeineVec3 scale) {
    const Caffeine::Vec3 value(scale.x, scale.y, scale.z);
    bool written = false;
    if (auto* transform = session.world.get<Caffeine::ECS::Transform>(entity)) {
        transform->scale = value;
        written = true;
    }
    if (auto* scale3d = session.world.get<Caffeine::ECS::Scale3D>(entity)) {
        scale3d->scale = value;
        written = true;
    } else if (session.world.has<Caffeine::ECS::Position3D>(entity) ||
               session.world.has<Caffeine::ECS::Rotation3D>(entity)) {
        // The renderer ignores Transform.scale for split entities: give it a Scale3D.
        session.world.add<Caffeine::ECS::Scale3D>(entity).scale = value;
        written = true;
    }
    if (!written) {
        auto& transform = session.world.add<Caffeine::ECS::Transform>(entity);
        transform.scale = value;
    }
}

CaffeineResult copyName(const char* name, char* buffer, std::size_t bufferSize) {
    if (!buffer || bufferSize == 0) return CAFFEINE_INVALID_ARGUMENT;
    if (!name) name = "";
    std::strncpy(buffer, name, bufferSize - 1);
    buffer[bufferSize - 1] = '\0';
    return CAFFEINE_OK;
}

}  // namespace

extern "C" {

CaffeineSession* caffeine_session_create(void) {
    return new (std::nothrow) CaffeineSession();
}

void caffeine_session_destroy(CaffeineSession* session) {
    if (session) {
        // The terrain cache is process-wide and keyed by entity id: drop this world's entries, or the next session's
        // entities (which count from zero again) would inherit another terrain's heights, splat map and layers.
        Caffeine::ECS::ComponentQuery terrains;
        terrains.with<Caffeine::ECS::TerrainComponent>();
        session->world.forEach<Caffeine::ECS::TerrainComponent>(
            terrains, [&](Caffeine::ECS::Entity entity, Caffeine::ECS::TerrainComponent&) {
                Caffeine::Terrain::TerrainCache::instance().removeEntity(entity);
            });
    }
    delete session;
}

int caffeine_capi_version(void) {
    return CAFFEINE_CAPI_VERSION;
}

CaffeineResult caffeine_session_load_scene(CaffeineSession* session, const char* path) {
    if (!session || !path || path[0] == '\0') return CAFFEINE_INVALID_ARGUMENT;

    Caffeine::Editor::SceneSerializer serializer(session->world);
    if (!serializer.deserialize(path)) return CAFFEINE_ERROR;

    session->scenePath = path;
    session->context.currentScenePath = path;
    const std::filesystem::path root = projectRootForScene(std::filesystem::path(path));
    session->context.projectRootPath = root.string();
    session->context.isDirty = false;
    session->cameraInitialized = false;

    const std::filesystem::path assetsDir = existingDirIgnoringCase(root, "assets");
    const std::filesystem::path rawDir =
        assetsDir.empty() ? std::filesystem::path() : existingDirIgnoringCase(assetsDir, "raw");
    if (!rawDir.empty()) {
        session->assetRoot = rawDir.string();
    } else if (!assetsDir.empty()) {
        session->assetRoot = assetsDir.string();
    } else {
        session->assetRoot.clear();
    }
    session->scanAssets();
    return CAFFEINE_OK;
}

int caffeine_dryad_available(void) {
#ifdef CF_HAS_DRYAD
    return 1;
#else
    return 0;
#endif
}

CaffeineResult caffeine_session_run_dryad(CaffeineSession* session, CaffeineEntity entityId,
                                          const char* scriptPath, float dt) {
#ifdef CF_HAS_DRYAD
    if (!session || !scriptPath || scriptPath[0] == '\0') return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    Caffeine::Script::DryadHost host;
    host.setWorld(&session->world);
    if (!session->context.projectRootPath.empty()) {
        host.setSearchRoot(session->context.projectRootPath);
    }
    std::string error;
    if (!host.load(scriptPath, &error)) return CAFFEINE_ERROR;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    if (!host.call(scriptPath, "onCreate", entity, 0.0f, &error)) return CAFFEINE_ERROR;
    if (!host.call(scriptPath, "onUpdate", entity, dt, &error)) return CAFFEINE_ERROR;
    session->context.isDirty = true;
    return CAFFEINE_OK;
#else
    (void)session;
    (void)entityId;
    (void)scriptPath;
    (void)dt;
    return CAFFEINE_ERROR;
#endif
}

const char* caffeine_session_scene_path(const CaffeineSession* session) {
    return session ? session->scenePath.c_str() : "";
}

int caffeine_session_is_dirty(const CaffeineSession* session) {
    return session && session->context.isDirty ? 1 : 0;
}

CaffeineResult caffeine_session_snapshot(const CaffeineSession* session, uint8_t** out_data,
                                          size_t* out_size, int* out_dirty) {
    if (!session || !out_data || !out_size) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Editor::SceneSerializer serializer(
        const_cast<Caffeine::ECS::World&>(session->world));
    std::vector<Caffeine::u8> buffer;
    if (!serializer.serializeToMemory(buffer, session->scenePath)) return CAFFEINE_ERROR;

    uint8_t* copy = nullptr;
    if (!buffer.empty()) {
        copy = new (std::nothrow) uint8_t[buffer.size()];
        if (!copy) return CAFFEINE_ERROR;
        std::memcpy(copy, buffer.data(), buffer.size());
    }
    *out_data = copy;
    *out_size = buffer.size();
    if (out_dirty) *out_dirty = session->context.isDirty ? 1 : 0;
    return CAFFEINE_OK;
}

void caffeine_session_free(void* data) {
    delete[] static_cast<uint8_t*>(data);
}

CaffeineResult caffeine_session_restore(CaffeineSession* session, const uint8_t* data,
                                         size_t size, int dirty) {
    if (!session || (!data && size > 0)) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Editor::SceneSerializer serializer(session->world);
    std::vector<Caffeine::u8> buffer;
    if (size > 0) buffer.assign(data, data + size);
    if (!serializer.deserializeFromMemory(buffer, session->scenePath)) return CAFFEINE_ERROR;
    session->context.isDirty = dirty != 0;
    session->context.selectEntity(Caffeine::ECS::Entity::INVALID);
    session->cameraInitialized = false;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_save_scene(CaffeineSession* session, const char* path) {
    if (!session || !path || path[0] == '\0') return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Editor::SceneSerializer serializer(session->world);
    if (!serializer.serialize(path)) return CAFFEINE_ERROR;
    session->scenePath = path;
    session->context.currentScenePath = path;
    session->context.isDirty = false;
    return CAFFEINE_OK;
}

uint32_t caffeine_session_entity_count(const CaffeineSession* session) {
    return session ? session->world.entityCount() : 0u;
}

CaffeineResult caffeine_session_entity_at(const CaffeineSession* session, uint32_t index,
                                          CaffeineEntityInfo* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;

    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    std::vector<CaffeineEntity> ids;
    Caffeine::ECS::ComponentQuery query;
    mutableSession.world.forEach(query, [&](Caffeine::ECS::Entity entity) {
        if (entity.isValid()) ids.push_back(entity.id());
    });
    std::sort(ids.begin(), ids.end());

    if (index >= ids.size()) return CAFFEINE_NOT_FOUND;
    out->id = ids[index];
    const Caffeine::ECS::Entity entity = entityOf(mutableSession, ids[index]);
    return copyName(
        Caffeine::Editor::getEntityName(mutableSession.world, entity),
        out->name, sizeof(out->name));
}

CaffeineResult caffeine_session_entity_name(const CaffeineSession* session,
                                            CaffeineEntity entityId, char* buffer,
                                            size_t buffer_size) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    return copyName(Caffeine::Editor::getEntityName(
                        mutableSession.world, entityOf(mutableSession, entityId)),
                    buffer, buffer_size);
}

CaffeineResult caffeine_session_entity_parent(const CaffeineSession* session,
                                              CaffeineEntity entityId,
                                              CaffeineEntity* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto* parent =
        mutableSession.world.get<Caffeine::Scene::Parent>(entityOf(mutableSession, entityId));
    *out = (parent && parent->parent.isValid()) ? parent->parent.id() : CAFFEINE_ENTITY_NONE;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_entity_parent(CaffeineSession* session,
                                                  CaffeineEntity entityId,
                                                  CaffeineEntity parentId) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    if (parentId == CAFFEINE_ENTITY_NONE) {
        session->world.remove<Caffeine::Scene::Parent>(entity);
        session->context.markDirty();
        return CAFFEINE_OK;
    }
    if (parentId == entityId || !entityAlive(*session, parentId)) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const Caffeine::ECS::Entity parent = entityOf(*session, parentId);
    Caffeine::ECS::Entity cursor = parent;
    for (int guard = 0; guard < 4096 && cursor.isValid(); ++guard) {
        if (cursor.id() == entityId) return CAFFEINE_INVALID_ARGUMENT;
        const auto* link = session->world.get<Caffeine::Scene::Parent>(cursor);
        if (!link) break;
        cursor = link->parent;
    }

    auto& link = session->world.add<Caffeine::Scene::Parent>(entity);
    link.parent = parent;
    link.dirty = true;
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineEntity caffeine_session_create_entity(CaffeineSession* session, const char* name) {
    if (!session) return CAFFEINE_ENTITY_NONE;
    const Caffeine::ECS::Entity entity = session->world.create(name);
    if (name && name[0] != '\0') {
        Caffeine::Editor::setEntityName(session->world, entity, name);
    }
    session->context.markDirty();
    return entity.id();
}

CaffeineResult caffeine_session_destroy_entity(CaffeineSession* session, CaffeineEntity entityId) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;

    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    session->world.destroy(entity);
    if (session->context.selectedEntity.id() == entityId) {
        session->context.selectEntity(Caffeine::ECS::Entity::INVALID);
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_entity_name(CaffeineSession* session, CaffeineEntity entityId,
                                                const char* name) {
    if (!session || !name) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    Caffeine::Editor::setEntityName(session->world, entityOf(*session, entityId), name);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_select_entity(CaffeineSession* session, CaffeineEntity entityId) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (entityId == CAFFEINE_ENTITY_NONE) {
        session->context.selectEntity(Caffeine::ECS::Entity::INVALID);
        return CAFFEINE_OK;
    }
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    session->context.selectEntity(entityOf(*session, entityId));
    return CAFFEINE_OK;
}

CaffeineEntity caffeine_session_selected_entity(const CaffeineSession* session) {
    if (!session || !session->context.selectedEntity.isValid()) return CAFFEINE_ENTITY_NONE;
    return session->context.selectedEntity.id();
}

CaffeineResult caffeine_session_entity_position(const CaffeineSession* session,
                                                CaffeineEntity entityId, CaffeineVec3* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;

    const Caffeine::ECS::Entity entity = entityOf(mutableSession, entityId);
    if (const auto* position =
            mutableSession.world.get<Caffeine::ECS::Position3D>(entity)) {
        // Split entities render from Position3D (see prefersSplitComponents).
        out->x = position->position.x;
        out->y = position->position.y;
        out->z = position->position.z;
        return CAFFEINE_OK;
    }
    if (const auto* transform = mutableSession.world.get<Caffeine::ECS::Transform>(entity)) {
        out->x = transform->position.x;
        out->y = transform->position.y;
        out->z = transform->position.z;
        return CAFFEINE_OK;
    }
    if (const auto* position =
            mutableSession.world.get<Caffeine::ECS::Position3D>(entity)) {
        out->x = position->position.x;
        out->y = position->position.y;
        out->z = position->position.z;
        return CAFFEINE_OK;
    }
    return CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_entity_rotation(const CaffeineSession* session,
                                                CaffeineEntity entityId,
                                                CaffeineVec3* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    return readRotation(mutableSession, entityOf(mutableSession, entityId), out)
               ? CAFFEINE_OK
               : CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_set_entity_rotation(CaffeineSession* session,
                                                    CaffeineEntity entityId,
                                                    CaffeineVec3 euler_degrees) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    writeRotation(*session, entityOf(*session, entityId), euler_degrees);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_entity_scale(const CaffeineSession* session,
                                             CaffeineEntity entityId,
                                             CaffeineVec3* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    return readScale(mutableSession, entityOf(mutableSession, entityId), out)
               ? CAFFEINE_OK
               : CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_set_entity_scale(CaffeineSession* session,
                                                 CaffeineEntity entityId,
                                                 CaffeineVec3 scale) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    writeScale(*session, entityOf(*session, entityId), scale);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_entity_world_position(const CaffeineSession* session,
                                                      CaffeineEntity entityId,
                                                      CaffeineVec3* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::Mat4 matrix = Caffeine::Scene::computeWorldMatrix(
        mutableSession.world, entityOf(mutableSession, entityId));
    const Caffeine::Vec3 point =
        matrix.transformPoint(Caffeine::Vec3(0.0f, 0.0f, 0.0f));
    out->x = point.x;
    out->y = point.y;
    out->z = point.z;
    return CAFFEINE_OK;
}

uint32_t caffeine_component_type_count(void) {
    return static_cast<uint32_t>(componentRegistry().size());
}

CaffeineResult caffeine_component_type_at(uint32_t index, CaffeineComponentTypeInfo* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    const auto& registry = componentRegistry();
    if (index >= registry.size()) return CAFFEINE_NOT_FOUND;
    const ComponentDesc& desc = registry[index];
    out->id = desc.id;
    copyText(out->name, sizeof(out->name), desc.name);
    out->field_count = static_cast<uint32_t>(desc.fields.size());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_component_type_field_at(uint32_t typeId, uint32_t field,
                                                CaffeineFieldInfo* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    const ComponentDesc* desc = componentTypeById(typeId);
    if (!desc || field >= desc->fields.size()) return CAFFEINE_NOT_FOUND;
    const FieldDesc& source = desc->fields[field];
    std::memset(out, 0, sizeof(*out));
    copyText(out->name, sizeof(out->name), source.name);
    out->kind = static_cast<CaffeineFieldKind>(source.kind);
    out->min_value = source.minValue;
    out->max_value = source.maxValue;
    out->step = source.step;
    const std::string options = joinOptions(source.options);
    copyText(out->enum_options, sizeof(out->enum_options), options.c_str());
    return CAFFEINE_OK;
}

uint32_t caffeine_session_entity_component_count(const CaffeineSession* session,
                                                CaffeineEntity entityId) {
    if (!session) return 0;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return 0;
    return static_cast<uint32_t>(
        presentComponents(mutableSession, entityOf(mutableSession, entityId)).size());
}

CaffeineResult caffeine_session_entity_component_at(const CaffeineSession* session,
                                                    CaffeineEntity entityId,
                                                    uint32_t index,
                                                    CaffeineComponentInfo* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto present = presentComponents(mutableSession, entityOf(mutableSession, entityId));
    if (index >= present.size()) return CAFFEINE_NOT_FOUND;
    const ComponentDesc& desc = *present[index];
    out->type_id = desc.id;
    copyText(out->name, sizeof(out->name), desc.name);
    out->field_count = static_cast<uint32_t>(desc.fields.size());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_entity_component_field_get(
    const CaffeineSession* session, CaffeineEntity entityId, uint32_t component,
    uint32_t field, CaffeineFieldValue* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto present = presentComponents(mutableSession, entityOf(mutableSession, entityId));
    if (component >= present.size()) return CAFFEINE_NOT_FOUND;
    const ComponentDesc& desc = *present[component];
    if (field >= desc.fields.size()) return CAFFEINE_NOT_FOUND;
    std::memset(out, 0, sizeof(*out));
    Refl::FieldValue value;
    if (!desc.fields[field].get(mutableSession.world, entityOf(mutableSession, entityId), value)) {
        return CAFFEINE_ERROR;
    }
    toC(value, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_entity_component_field_set(
    CaffeineSession* session, CaffeineEntity entityId, uint32_t component,
    uint32_t field, const CaffeineFieldValue* value) {
    if (!session || !value) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const auto present = presentComponents(*session, entityOf(*session, entityId));
    if (component >= present.size()) return CAFFEINE_NOT_FOUND;
    const ComponentDesc& desc = *present[component];
    if (field >= desc.fields.size()) return CAFFEINE_NOT_FOUND;
    Refl::FieldValue converted;
    fromC(*value, converted);
    if (!desc.fields[field].set(session->world, entityOf(*session, entityId), converted)) {
        return CAFFEINE_ERROR;
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_add_component(CaffeineSession* session,
                                              CaffeineEntity entityId,
                                              uint32_t typeId) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ComponentDesc* desc = componentTypeById(typeId);
    if (!desc) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    if (!desc->has(session->world, entity)) {
        desc->add(session->world, entity);
        session->context.markDirty();
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_remove_component(CaffeineSession* session,
                                                 CaffeineEntity entityId,
                                                 uint32_t typeId) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ComponentDesc* desc = componentTypeById(typeId);
    if (!desc) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    if (!desc->has(session->world, entity)) return CAFFEINE_NOT_FOUND;
    desc->remove(session->world, entity);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_entity_position(CaffeineSession* session,
                                                    CaffeineEntity entityId,
                                                    CaffeineVec3 position) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;

    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    bool touched = false;
    if (auto* transform = session->world.get<Caffeine::ECS::Transform>(entity)) {
        transform->position = Caffeine::Vec3(position.x, position.y, position.z);
        touched = true;
    }
    if (auto* position3d = session->world.get<Caffeine::ECS::Position3D>(entity)) {
        position3d->position = Caffeine::Vec3(position.x, position.y, position.z);
        touched = true;
    }
    if (!touched) {
        Caffeine::ECS::Transform transform;
        transform.position = Caffeine::Vec3(position.x, position.y, position.z);
        session->world.add<Caffeine::ECS::Transform>(entity, transform);
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_entity_world_position(CaffeineSession* session,
                                                          CaffeineEntity entityId,
                                                          CaffeineVec3 position) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;

    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    Caffeine::Mat4 local = Caffeine::Mat4::identity();
    if (const auto* link = session->world.get<Caffeine::Scene::Parent>(entity);
        link && link->parent.isValid() && link->parent.id() != entityId) {
        local = Caffeine::Scene::computeWorldMatrix(session->world, link->parent).inverted();
    }
    const Caffeine::Vec3 converted = local.transformPoint(
        Caffeine::Vec3(position.x, position.y, position.z));
    return caffeine_session_set_entity_position(
        session, entityId, {converted.x, converted.y, converted.z});
}

void caffeine_session_set_simulating(CaffeineSession* session, int32_t simulating) {
    if (session) session->simulating = simulating != 0;
}

int32_t caffeine_session_simulating(const CaffeineSession* session) {
    return session && session->simulating ? 1 : 0;
}

void caffeine_session_tick(CaffeineSession* session, float delta_time) {
    if (!session) return;
    // The running game advances the scene by its own tick (caffeine_session_game_tick).
    if (session->gameRunning) return;
    session->lastDelta = delta_time;
    ++session->frameIndex;
    // Water surfaces animate in the editor too (previewInEditor).
    Caffeine::Scene::tickNaturalFluids(session->world, delta_time, true);
    // Animation follows the simulation clock: a stopped scene stays where it is (the editor's Play starts it).
    if (session->simulating) session->animation.onUpdate(session->world, delta_time);
}

// The scene's volumetric audio: voices from the Audio Emitters, boxes from the Acoustic Obstacles, the camera as the ears.
static void driveVolumetricAudio(CaffeineSession& session, const Caffeine::Render::GpuSceneCamera& camera) {
    if (!session.volumetric) {
        // Nothing is created until a scene asks for it.
        bool asked = false;
        Caffeine::ECS::ComponentQuery q;
        q.with<Caffeine::Audio::VolumetricAudioComponent>();
        session.world.forEach<Caffeine::Audio::VolumetricAudioComponent>(
            q, [&](Caffeine::ECS::Entity, Caffeine::Audio::VolumetricAudioComponent& c) { asked = asked || c.enabled; });
        if (!asked) return;
        session.volumetric = std::make_unique<Caffeine::Audio::VolumetricAudio>(48000);
        session.volumetricScene = std::make_unique<Caffeine::Audio::SceneAudio>(*session.volumetric);
    }
    std::vector<std::string> roots;
    if (!session.assetRoot.empty()) {
        roots.push_back(session.assetRoot);
        roots.push_back(session.assetRoot + "/Audio");
    }
    if (!session.context.projectRootPath.empty()) roots.push_back(session.context.projectRootPath);
    session.volumetricScene->setSearchRoots(std::move(roots));
    Caffeine::Vec3 forward = camera.focus - camera.position;
    // The time the audio has advanced since the last frame: the monitor's fixed step, or the wall clock when a device is
    // playing (it mixes on its own thread, in real time).
    float interval = 1.0f / 60.0f;
    const auto now = std::chrono::steady_clock::now();
    if (session.volumetric->deviceOpen()) {
        interval = std::clamp(std::chrono::duration<float>(now - session.volumetricLastSync).count(), 0.004f, 0.1f);
    }
    session.volumetricLastSync = now;
    session.volumetricScene->sync(session.world, camera.position, forward, interval);
    if (session.volumetricOutput && !session.volumetric->deviceOpen()) session.volumetric->openDevice(session.volumetricDevice);
    // Without a device the mixer still runs, silently, so Doppler, delay and the debug state keep moving.
    session.volumetric->monitor(1.0f / 60.0f);
}

// Takes the thunder that arrived this frame, and drives the weather's sound from the same weather the frame drew.
static void driveWeatherSound(CaffeineSession& session, const Caffeine::Render::GpuSceneCamera& camera) {
    if (!session.sceneRenderer) return;
    Caffeine::Scene::ThunderEvent events[16];
    const uint32_t arrived = session.sceneRenderer->pollThunder(events, 16);
    for (uint32_t i = 0; i < arrived; ++i) {
        if (session.thunderQueue.size() >= 64) session.thunderQueue.erase(session.thunderQueue.begin());
        session.thunderQueue.push_back(events[i]);
    }
    const Caffeine::Scene::WeatherResolved& weather = session.sceneRenderer->weather();
    // With volumetric audio on the weather is played by that mixer (rain and wind as ambient layers, each clap as a sound
    // in the sky), so walls muffle it and rooms ring with it; the older player only follows the weather.
    const bool volumetric = session.volumetricScene && session.volumetricScene->enabled();
    Caffeine::Audio::WeatherThunder claps[16];
    for (uint32_t i = 0; i < arrived; ++i) claps[i] = {events[i].distance, events[i].azimuth, events[i].volume};
    if (session.volumetricScene) {
        Caffeine::Audio::SceneAudio::WeatherFeed feed;
        feed.enabled = weather.audio;
        feed.volume = weather.audioVolume;
        feed.rain = weather.rain;
        feed.rainIntensity = weather.rainIntensity;
        feed.windSpeed = weather.rainWindSpeed;
        feed.gust = session.sceneRenderer->weatherWindGust();
        Caffeine::Audio::SceneAudio::ThunderClap sky[16];
        for (uint32_t i = 0; i < arrived; ++i) sky[i] = {events[i].distance, events[i].azimuth, events[i].volume};
        session.volumetricScene->feedWeather(feed, sky, arrived, 1.0f / 60.0f);
    }
    if (!weather.audio) {
        if (session.weatherAudio) session.weatherAudio->stop();
        return;
    }
    // A player made on the silent device cannot play when the volumetric audio goes off: make it again then.
    if (session.weatherAudio && session.weatherAudioSilent && !volumetric) {
        session.weatherAudio.reset();
        session.weatherAudioSilent = false;
    }
    if (volumetric && !session.weatherAudio) {
        session.nullSink = std::make_unique<Caffeine::Audio::NullAudioSink>();
        session.weatherAudio = std::make_unique<Caffeine::Audio::WeatherAudio>(*session.nullSink);
        session.weatherAudioSilent = true;
    }
    if (!volumetric && !session.audio && !session.audioTried) {
        session.audioTried = true;
        auto service = std::make_unique<Caffeine::Audio::AudioService>();
        if (!service->init()) std::fprintf(stderr, "caffeine: no audio device, the weather's sound is off\n");
        session.audio = std::move(service);
        session.audioSink = std::make_unique<Caffeine::Audio::AudioServiceSink>(*session.audio);
    }
    if (!volumetric && !session.weatherAudio && session.audioSink) {
        session.weatherAudio = std::make_unique<Caffeine::Audio::WeatherAudio>(*session.audioSink);
    }
    if (!session.weatherAudio) return;
    session.weatherAudio->setMuted(volumetric);
    Caffeine::Audio::WeatherAudio::Frame frame;
    frame.weather.rain = weather.rain;
    frame.weather.rainIntensity = weather.rainIntensity;
    frame.weather.windSpeed = weather.rainWindSpeed;
    frame.weather.gust = session.sceneRenderer->weatherWindGust();
    const Caffeine::Vec3 forward = camera.focus - camera.position;
    frame.listenerYaw = std::atan2(forward.x, forward.z);
    frame.thunder = claps;
    frame.thunderCount = arrived;
    frame.dt = 1.0f / 60.0f;
    session.weatherAudio->setVolume(weather.audioVolume);
    session.weatherAudio->update(frame);
    if (session.audio) session.audio->update(frame.dt);
}

// The camera a scene view looks through: the camera preview's chosen entity, else the active Camera 3D, else the first one.
static bool findSceneCamera(CaffeineSession& session, int32_t view, Caffeine::ECS::Entity& out) {
    auto& world = session.world;
    if (view == 1 && session.previewCamera != UINT32_MAX) {
        Caffeine::ECS::Entity chosen(session.previewCamera, &world);
        if (chosen.isValid() && world.isEntityAlive(chosen) && world.has<Caffeine::ECS::Camera3DComponent>(chosen)) {
            out = chosen;
            return true;
        }
    }
    bool found = false;
    Caffeine::ECS::ComponentQuery activeQuery;
    activeQuery.with<Caffeine::ECS::Camera3DComponent>();
    activeQuery.with<Caffeine::ECS::CameraActiveComponent>();
    world.forEach<Caffeine::ECS::Camera3DComponent, Caffeine::ECS::CameraActiveComponent>(
        activeQuery, [&](Caffeine::ECS::Entity entity, Caffeine::ECS::Camera3DComponent&,
                         Caffeine::ECS::CameraActiveComponent&) {
            if (!found) {
                out = entity;
                found = true;
            }
        });
    if (found) return true;
    Caffeine::ECS::ComponentQuery anyQuery;
    anyQuery.with<Caffeine::ECS::Camera3DComponent>();
    world.forEach<Caffeine::ECS::Camera3DComponent>(
        anyQuery, [&](Caffeine::ECS::Entity entity, Caffeine::ECS::Camera3DComponent&) {
            if (!found) {
                out = entity;
                found = true;
            }
        });
    return found;
}

// Builds the render camera of a Camera 3D entity from its world matrix (the same convention as caffeine-runtime).
static bool buildSceneCamera(CaffeineSession& session, Caffeine::ECS::Entity entity, float aspect,
                             Caffeine::Render::GpuSceneCamera& camera) {
    auto& world = session.world;
    const auto* component = world.get<Caffeine::ECS::Camera3DComponent>(entity);
    if (!component) return false;
    // A camera that was never placed sits at the origin looking down -Z.
    const auto* transform = world.get<Caffeine::Scene::WorldTransform>(entity);
    const Caffeine::Mat4 m = transform ? transform->matrix : Caffeine::Mat4::identity();
    auto axis = [&](int column, const Caffeine::Vec3& fallback) {
        Caffeine::Vec3 a(m(0, column), m(1, column), m(2, column));
        const float lengthSquared = a.lengthSquared();
        return lengthSquared > 0.000001f ? a / std::sqrt(lengthSquared) : fallback;
    };
    const Caffeine::Vec3 position = m.transformPoint(Caffeine::Vec3(0.0f, 0.0f, 0.0f));
    const Caffeine::Vec3 right = axis(0, Caffeine::Vec3(1.0f, 0.0f, 0.0f));
    const Caffeine::Vec3 up = axis(1, Caffeine::Vec3(0.0f, 1.0f, 0.0f));
    const Caffeine::Vec3 forward = (-1.0f * axis(2, Caffeine::Vec3(0.0f, 0.0f, -1.0f))).normalized();
    Caffeine::Mat4 view = Caffeine::Mat4::identity();
    view(0, 0) = right.x;
    view(0, 1) = right.y;
    view(0, 2) = right.z;
    view(1, 0) = up.x;
    view(1, 1) = up.y;
    view(1, 2) = up.z;
    view(2, 0) = -forward.x;
    view(2, 1) = -forward.y;
    view(2, 2) = -forward.z;
    view(0, 3) = -right.dot(position);
    view(1, 3) = -up.dot(position);
    view(2, 3) = forward.dot(position);
    const float fov = std::clamp(component->fov, 5.0f, 150.0f) * 3.14159265f / 180.0f;
    const float nearClip = std::max(component->nearClip, 0.01f);
    const float farClip = std::max(component->farClip, nearClip + 1.0f);
    camera.position = position;
    camera.focus = position + forward;
    camera.view = view;
    camera.proj = Caffeine::Mat4::perspective(fov, aspect, nearClip, farClip);
    camera.fovRad = fov;
    camera.nearClip = nearClip;
    camera.farClip = farClip;
    return true;
}

static bool renderFrame(CaffeineSession& session, uint32_t width, uint32_t height) {
    if (!session.ensureRender(width, height)) return false;

    // Resolve parent links before anything reads Scene::WorldTransform: the
    // renderer (and the bounds below) consume the cached world matrix, so a
    // child must inherit its group's transform every frame.
    Caffeine::Scene::propagateTransforms(session.world);
    Caffeine::Scene::syncTerrainMeshes(session.world);

    Caffeine::Vec3 min(std::numeric_limits<float>::max(),
                       std::numeric_limits<float>::max(),
                       std::numeric_limits<float>::max());
    Caffeine::Vec3 max(-std::numeric_limits<float>::max(),
                       -std::numeric_limits<float>::max(),
                       -std::numeric_limits<float>::max());
    bool any = false;

    Caffeine::ECS::ComponentQuery query;
    query.with<Caffeine::Scene::WorldTransform>();
    session.world.forEach<Caffeine::Scene::WorldTransform>(
        query, [&](Caffeine::ECS::Entity, Caffeine::Scene::WorldTransform& transform) {
            const Caffeine::Vec3 point =
                transform.matrix.transformPoint(Caffeine::Vec3(0.0f, 0.0f, 0.0f));
            min = Caffeine::Vec3(std::min(min.x, point.x), std::min(min.y, point.y),
                                 std::min(min.z, point.z));
            max = Caffeine::Vec3(std::max(max.x, point.x), std::max(max.y, point.y),
                                 std::max(max.z, point.z));
            any = true;
        });

    Caffeine::Vec3 center(0.0f, 0.0f, 0.0f);
    float radius = 10.0f;
    if (any) {
        center = Caffeine::Vec3((min.x + max.x) * 0.5f, (min.y + max.y) * 0.5f,
                                (min.z + max.z) * 0.5f);
        radius = std::max((max - min).length() * 0.5f, 2.0f);
    }

    if (!session.cameraInitialized) {
        session.camera.yaw = 0.65f;
        session.camera.pitch = 0.35f;
        session.camera.distance = std::max(radius * 2.5f, 5.0f);
        session.camera.focus = {center.x, center.y, center.z};
        session.cameraInitialized = true;
    }
    const Caffeine::Vec3 focus(session.camera.focus.x, session.camera.focus.y,
                               session.camera.focus.z);
    const float distance = std::max(session.camera.distance, 1.0f);
    const Caffeine::Vec3 cameraPosition = Caffeine::Editor::editorCameraPosition(
        session.camera.yaw, session.camera.pitch, distance, focus);
    const float aspect = static_cast<float>(width) / static_cast<float>(height);
    const float visibleRange =
        std::max(std::abs(distance), std::abs(cameraPosition.y));
    const float farClip = std::min(
        50000.0f, std::max(5000.0f, (distance + std::abs(cameraPosition.y)) * 20.0f));
    // Keep the depth range useful when the editor is zoomed far out. A fixed
    // 0.1 near plane with a 50k far plane turns the ground grid and terrain
    // into z-fighting confetti.
    const float nearClip = std::clamp(distance * 0.002f, 0.1f, 50.0f);

    Caffeine::Render::GpuSceneCamera camera;
    camera.position = cameraPosition;
    camera.focus = focus;
    camera.view = Caffeine::Mat4::lookAt(cameraPosition, focus,
                                         Caffeine::Vec3(0.0f, 1.0f, 0.0f));
    camera.proj = Caffeine::Mat4::perspective(1.0472f, aspect, nearClip, farClip);
    camera.fovRad = 1.0472f;
    camera.nearClip = nearClip;
    camera.farClip = farClip;

    // A scene view looks through a Camera 3D of the scene instead of the editor's orbit camera.
    const bool sceneView = session.activeView >= 0;
    Caffeine::ECS::Entity sceneCamera = Caffeine::ECS::Entity::INVALID;
    if (sceneView) {
        if (!findSceneCamera(session, session.activeView, sceneCamera) ||
            !buildSceneCamera(session, sceneCamera, aspect, camera)) {
            return false;
        }
    }

    Caffeine::Render::GpuSceneRenderOptions options;
    options.enableShadows = session.viewportSettings.shadows != 0;
    options.renderScale =
        std::clamp(session.viewportSettings.render_scale, 0.5f, 2.0f);
    // The clock (clouds, weather, wind, water, sound) advances once per step of the simulation, by whichever view
    // draws first. Playing the game, a step is a game tick (the editor viewport, Gameplay and Camera tabs all show
    // it, whichever are on screen); otherwise only the editor viewport steps, by 1/60 s a frame. No view on screen,
    // no step: the game's physics and scripts go on, only the picture-bound parts wait.
    float clockStep = 0.0f;
    if (session.simulating) {
        if (session.gameRunning) {
            clockStep = session.pendingClockStep;
            session.pendingClockStep = 0.0f;
        } else if (session.activeView == -1) {
            clockStep = 1.0f / 60.0f;
        }
    }
    const bool clockView = clockStep > 0.0f;
    options.deltaTime = clockStep;
    options.viewId = session.activeView == -1 ? 1u : 2u + static_cast<uint32_t>(session.activeView);
    options.resolveFeaturesFromScene = true;
    options.resolveEnvironmentFromScene = true;
    // The scene's Post Process, as the game draws it; without one, the defaults. The anti-aliasing is the viewport's own.
    options.resolvePostProcessFromScene = true;
    options.postProcessCamera = sceneCamera;
    options.postProcess = Caffeine::Render::PostProcessStack::defaults();
    options.overrideAntiAliasing = true;
    options.antiAliasingOverride.enabled = session.viewportSettings.anti_aliasing > 0;
    options.antiAliasingOverride.mode =
        session.viewportSettings.anti_aliasing == 2 ? 1u : 0u;
    options.antiAliasingOverride.sharpness = 0.5f;

    if (session.viewportSettings.show_grid && !sceneView) {
        float spacing = 1.0f;
        while (visibleRange / spacing > 40.0f) spacing *= 2.0f;
        while (visibleRange / spacing < 8.0f && spacing > 0.25f) spacing *= 0.5f;
        options.grid.enabled = true;
        options.grid.cellSize = std::max(spacing, 0.25f);
        options.grid.majorEvery = 10.0f;
        options.grid.fadeDistance = std::max(visibleRange * 8.0f, 60.0f);
        // At extreme zoom the grid sits on an almost coplanar terrain and its
        // screen-space derivatives alias into dashed lines. Fade it out before
        // that happens instead of showing broken reference lines.
        const float fade = std::clamp((visibleRange - 1500.0f) / 3500.0f, 0.0f, 1.0f);
        options.grid.opacity = 1.0f - fade * fade * (3.0f - 2.0f * fade);
    }

    Caffeine::RHI::CommandBuffer* command = session.renderDevice->beginOffscreen();
    if (!command) return false;
    session.sceneRenderer->renderWithCamera(
        command, session.world, camera, session.colorTarget, nullptr, width, height,
        session.context.projectRootPath, options);
#ifdef CF_HAS_SDL3
    if (!session.rigOverlay) {
        session.rigOverlay = std::make_unique<Caffeine::Render::Scene2DOverlay>();
        session.rigOverlay->attach(session.renderDevice.get(), Caffeine::RHI::TextureFormat::R8G8B8A8_UNORM);
    }
    session.rigOverlay->draw(command, session.colorTarget, session.world, camera.proj * camera.view,
                             session.context.projectRootPath);
#endif
    session.renderDevice->endOffscreen(command);
    // Sound is part of the simulation: a paused scene is silent (the device closes and reopens on Play).
    if (session.simulating && clockView) {
        driveVolumetricAudio(session, camera);
        driveWeatherSound(session, camera);
    } else if (!session.simulating && session.volumetric && session.volumetric->deviceOpen()) {
        session.volumetric->closeDevice();
    }
    return true;
}

CaffeineResult caffeine_session_render(CaffeineSession* session, uint32_t width,
                                       uint32_t height, uint8_t* pixels,
                                       size_t pixel_bytes) {
    if (!session || !pixels || width == 0 || height == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const size_t required = static_cast<size_t>(width) * height * 4u;
    if (pixel_bytes < required) return CAFFEINE_INVALID_ARGUMENT;
    if (!renderFrame(*session, width, height)) return CAFFEINE_ERROR;

    std::vector<uint8_t> readback;
    if (!session->renderDevice->readTexture(session->colorTarget, readback)) {
        return CAFFEINE_ERROR;
    }
    const size_t copySize = std::min(readback.size(), required);
    std::memcpy(pixels, readback.data(), copySize);
    session->renderDevice->releaseOffscreenResources();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_render_begin(CaffeineSession* session, uint32_t width,
                                             uint32_t height) {
    if (!session || width == 0 || height == 0) return CAFFEINE_INVALID_ARGUMENT;
    if (session->readbackPending) return CAFFEINE_ERROR;
    if (!renderFrame(*session, width, height)) return CAFFEINE_ERROR;

    SDL_GPUDevice* device = session->renderDevice->nativeDevice();
    if (!device || !session->colorTarget) return CAFFEINE_ERROR;

    // The previous fence has already been polled (readbackPending is false);
    // release it and keep the transfer buffer for the next frame instead of
    // allocating/freeing several megabytes every 33 ms.
    session->releaseReadbackFence();
    const Uint32 requiredBytes = static_cast<Uint32>(width) * height * 4u;
    if (!session->readbackTransfer || session->readbackCapacity < requiredBytes) {
        if (session->readbackTransfer) {
            SDL_ReleaseGPUTransferBuffer(device, session->readbackTransfer);
        }
        SDL_GPUTransferBufferCreateInfo info{};
        info.usage = SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD;
        info.size = requiredBytes;
        session->readbackTransfer = SDL_CreateGPUTransferBuffer(device, &info);
        session->readbackCapacity = session->readbackTransfer ? info.size : 0;
        if (!session->readbackTransfer) return CAFFEINE_ERROR;
    }

    SDL_GPUTransferBuffer* transfer = session->readbackTransfer;
    SDL_GPUCommandBuffer* command = SDL_AcquireGPUCommandBuffer(device);
    if (!command) {
        session->releaseReadback();
        return CAFFEINE_ERROR;
    }

    SDL_GPUCopyPass* copy = SDL_BeginGPUCopyPass(command);
    SDL_GPUTextureRegion source{};
    source.texture = session->colorTarget->handle;
    source.w = width;
    source.h = height;
    source.d = 1;
    SDL_GPUTextureTransferInfo destination{};
    destination.transfer_buffer = transfer;
    destination.pixels_per_row = width;
    destination.rows_per_layer = height;
    SDL_DownloadFromGPUTexture(copy, &source, &destination);
    SDL_EndGPUCopyPass(copy);

    SDL_GPUFence* fence = SDL_SubmitGPUCommandBufferAndAcquireFence(command);
    if (!fence) {
        session->releaseReadback();
        SDL_WaitForGPUIdle(device);
        session->renderDevice->releaseOffscreenResources();
        return CAFFEINE_ERROR;
    }

    session->readbackFence = fence;
    session->readbackWidth = width;
    session->readbackHeight = height;
    session->readbackPending = true;
    return CAFFEINE_OK;
}

// The game (v23): the scene's simulation run as the compiled game runs it.
CaffeineResult caffeine_session_game_start(CaffeineSession* session) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!session->game) session->game = std::make_unique<Caffeine::Runtime::GameSimulation>();
    Caffeine::Scene::propagateTransforms(session->world);
    // Scripts failing to start (no Lua) still leaves the physics and the rest running.
    session->game->start(session->world, session->context.projectRootPath, session->scenePath);
    session->gameRunning = true;
    return CAFFEINE_OK;
}

void caffeine_session_game_stop(CaffeineSession* session) {
    if (!session) return;
    if (session->game) session->game->stop();
    session->gameRunning = false;
}

int32_t caffeine_session_game_running(const CaffeineSession* session) {
    return session && session->gameRunning ? 1 : 0;
}

CaffeineResult caffeine_session_game_tick(CaffeineSession* session, float delta_time) {
    if (!session || !session->gameRunning || !session->game) return CAFFEINE_INVALID_ARGUMENT;
    session->lastDelta = delta_time;
    ++session->frameIndex;
    {
        CF_PROFILE_SCOPE("Game::tick");
        session->game->update(session->world, delta_time);
    }
    // A hidden game has nothing to catch up on: a quarter of a second is the most a view takes at once.
    session->pendingClockStep = std::min(session->pendingClockStep + std::clamp(delta_time, 0.0f, 0.1f), 0.25f);
    return CAFFEINE_OK;
}

void caffeine_session_game_key(CaffeineSession* session, uint32_t scancode, int32_t down) {
    if (!session || !session->game || !session->gameRunning) return;
    if (down) session->game->keyDown(scancode);
    else session->game->keyUp(scancode);
}

void caffeine_session_game_release_keys(CaffeineSession* session) {
    if (session && session->game && session->gameRunning) session->game->releaseAllKeys();
}

void caffeine_session_game_mouse(CaffeineSession* session, float x, float y, uint32_t button, int32_t down) {
    if (!session || !session->game || !session->gameRunning) return;
    session->game->mouseMove(x, y);
    if (button != 0) session->game->mouseButton(button, down != 0);
}

CaffeineResult caffeine_session_game_state(const CaffeineSession* session, CaffeineGameState* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    out->running = session->gameRunning ? 1 : 0;
    out->scripts_running = session->game && session->game->scriptsRunning() ? 1 : 0;
    out->frames = session->game ? session->game->frames() : 0;
    out->time_s = session->game ? session->game->time() : 0.0f;
    return CAFFEINE_OK;
}

// Scene views (v23).
namespace {
struct ViewScope {
    CaffeineSession& session;
    int32_t index;
    ViewScope(CaffeineSession& s, int32_t i) : session(s), index(i) {
        if (index >= 0) session.swapView(session.views[index]);
        session.activeView = index;
    }
    ~ViewScope() {
        if (index >= 0) session.swapView(session.views[index]);
        session.activeView = -1;
    }
};
bool validView(int32_t view) { return view == 0 || view == 1; }
}  // namespace

CaffeineResult caffeine_session_scene_camera(const CaffeineSession* session, int32_t view, uint32_t* entity,
                                             float* fov_degrees) {
    if (!session || !validView(view)) return CAFFEINE_INVALID_ARGUMENT;
    auto* mutableSession = const_cast<CaffeineSession*>(session);
    Caffeine::ECS::Entity found;
    if (!findSceneCamera(*mutableSession, view, found)) return CAFFEINE_ERROR;
    if (entity) *entity = found.id();
    if (fov_degrees) {
        const auto* component = mutableSession->world.get<Caffeine::ECS::Camera3DComponent>(found);
        *fov_degrees = component ? component->fov : 60.0f;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_preview_camera(CaffeineSession* session, uint32_t entity) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->previewCamera = entity;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_view_render_begin(CaffeineSession* session, int32_t view, uint32_t width,
                                                  uint32_t height) {
    if (!session || !validView(view)) return CAFFEINE_INVALID_ARGUMENT;
    CF_PROFILE_SCOPE(view == 0 ? "SceneView::game" : "SceneView::camera");
    ViewScope scope(*session, view);
    return caffeine_session_render_begin(session, width, height);
}

CaffeineRenderState caffeine_session_view_render_poll(CaffeineSession* session, int32_t view, uint8_t* pixels,
                                                      size_t pixel_bytes) {
    if (!session || !validView(view)) return CAFFEINE_RENDER_FAILED;
    ViewScope scope(*session, view);
    return caffeine_session_render_poll(session, pixels, pixel_bytes);
}

CaffeineRenderState caffeine_session_render_poll(CaffeineSession* session, uint8_t* pixels,
                                                size_t pixel_bytes) {
    if (!session || !session->readbackPending) return CAFFEINE_RENDER_IDLE;
    if (!pixels) return CAFFEINE_RENDER_FAILED;

    const size_t required =
        static_cast<size_t>(session->readbackWidth) * session->readbackHeight * 4u;
    if (pixel_bytes < required) return CAFFEINE_RENDER_FAILED;

    SDL_GPUDevice* device = session->renderDevice->nativeDevice();
    if (!device || !SDL_QueryGPUFence(device, session->readbackFence)) {
        return CAFFEINE_RENDER_PENDING;
    }

    const void* mapped = SDL_MapGPUTransferBuffer(device, session->readbackTransfer, false);
    if (!mapped) {
        session->releaseReadback();
        if (!session->anyFramePending()) session->renderDevice->releaseOffscreenResources();
        return CAFFEINE_RENDER_FAILED;
    }
    std::memcpy(pixels, mapped, required);
    SDL_UnmapGPUTransferBuffer(device, session->readbackTransfer);
    session->releaseReadbackFence();
    session->readbackPending = false;
    session->readbackWidth = 0;
    session->readbackHeight = 0;
    if (!session->anyFramePending()) session->renderDevice->releaseOffscreenResources();
    return CAFFEINE_RENDER_READY;
}

CaffeineResult caffeine_session_set_camera(CaffeineSession* session, CaffeineCamera camera) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->camera = camera;
    session->cameraInitialized = true;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_get_camera(const CaffeineSession* session,
                                           CaffeineCamera* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = session->camera;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_viewport_settings(
    CaffeineSession* session, CaffeineViewportSettings settings) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    settings.show_grid = settings.show_grid ? 1 : 0;
    settings.anti_aliasing = std::clamp(settings.anti_aliasing, 0, 2);
    settings.render_scale = std::clamp(settings.render_scale, 0.5f, 2.0f);
    session->viewportSettings = settings;
    return CAFFEINE_OK;
}

int caffeine_session_loading(const CaffeineSession* session) {
#ifdef CF_HAS_SDL3
    if (!session) return 0;
    const bool textures = Caffeine::Render::GpuTextureCache::instance().loading();
    return textures || Caffeine::Render::vegetationLodsLoading() ? 1 : 0;
#else
    (void)session;
    return 0;
#endif
}

CaffeineResult caffeine_session_get_viewport_settings(
    const CaffeineSession* session, CaffeineViewportSettings* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = session->viewportSettings;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_asset_root(CaffeineSession* session, const char* path) {
    if (!session || !path) return CAFFEINE_INVALID_ARGUMENT;
    const bool rootWasAssetRoot = session->context.projectRootPath.empty() ||
                                  session->context.projectRootPath == session->assetRoot;
    session->assetRoot = path;
    // Without a loaded project the asset root is the only folder there is: relative asset paths (a mesh at
    // "Models/Nature/oak.obj") resolve against the project root, so it stands in until a scene sets the real one.
    if (rootWasAssetRoot) {
        session->context.projectRootPath = path;
    }
    session->scanAssets();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_refresh_assets(CaffeineSession* session) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->scanAssets();
    return CAFFEINE_OK;
}

uint32_t caffeine_session_asset_count(const CaffeineSession* session) {
    return session ? static_cast<uint32_t>(session->assets.size()) : 0u;
}

CaffeineResult caffeine_session_asset_at(const CaffeineSession* session, uint32_t index,
                                         CaffeineAssetInfo* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    if (index >= session->assets.size()) return CAFFEINE_NOT_FOUND;
    const AssetEntry& entry = session->assets[index];
    std::strncpy(out->name, entry.name.c_str(), sizeof(out->name) - 1);
    out->name[sizeof(out->name) - 1] = '\0';
    std::strncpy(out->relative_path, entry.relativePath.c_str(),
                 sizeof(out->relative_path) - 1);
    out->relative_path[sizeof(out->relative_path) - 1] = '\0';
    std::strncpy(out->kind, entry.kind.c_str(), sizeof(out->kind) - 1);
    out->kind[sizeof(out->kind) - 1] = '\0';
    out->size_bytes = entry.sizeBytes;
    out->is_directory = entry.isDirectory ? 1 : 0;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_asset_path(const CaffeineSession* session,
                                             const char* relative_path, char* buffer,
                                             size_t buffer_size) {
    if (!session || !relative_path || !buffer || buffer_size == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    std::filesystem::path resolved(relative_path);
    if (!resolved.is_absolute() && !session->assetRoot.empty()) {
        resolved = std::filesystem::path(session->assetRoot) / resolved;
    }
    std::error_code ec;
    const std::filesystem::path canonical = std::filesystem::weakly_canonical(resolved, ec);
    copyText(buffer, buffer_size, (ec ? resolved : canonical).generic_string().c_str());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_asset_project_path(const CaffeineSession* session,
                                                     const char* relative_path, char* buffer,
                                                     size_t buffer_size) {
    if (!session || !relative_path || !buffer || buffer_size == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    copyText(buffer, buffer_size, assetToProjectPath(*session, relative_path).c_str());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_asset_reference(CaffeineSession* session, const char* path, int import,
                                                CaffeineAssetReference* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    std::memset(out, 0, sizeof(*out));
    out->status = CAFFEINE_REF_EMPTY;
    if (!path) return CAFFEINE_OK;

    // The manager follows the session's folders: set them from the session on every call, so a project that
    // was opened, or an asset root that was changed, is always what references resolve against.
    Caffeine::Assets::AssetManager& manager = session->assetManager;
    manager.setProjectRoot(session->context.projectRootPath);
    manager.setAssetRoot(session->assetRoot);
    manager.setEngineAssetRoot(Caffeine::Assets::MeshCache::engineAssetsRoot());

    const Caffeine::Assets::AssetReference ref = import ? manager.importReference(path)
                                                        : manager.resolveReference(path);
    out->status = static_cast<int>(ref.status);
    out->engine_asset = ref.origin == Caffeine::Assets::ReferenceOrigin::Engine ? 1 : 0;
    out->imported = ref.imported ? 1 : 0;
    copyText(out->project_path, sizeof(out->project_path), ref.projectPath.c_str());
    copyText(out->asset_path, sizeof(out->asset_path), ref.assetPath.c_str());
    copyText(out->absolute_path, sizeof(out->absolute_path), ref.absolutePath.c_str());
    copyText(out->kind, sizeof(out->kind), ref.kind.c_str());
    if (ref.imported) session->scanAssets();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_resolve_path(const CaffeineSession* session, const char* path,
                                                char* buffer, size_t buffer_size) {
    if (!session || !path || !buffer || buffer_size == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const std::string resolved = Caffeine::Assets::MeshCache::resolveTexturePath(
        path, session->context.projectRootPath);
    if (!resolved.empty()) {
        copyText(buffer, buffer_size, resolved.c_str());
        return CAFFEINE_OK;
    }
    std::filesystem::path fallback(path);
    if (!fallback.is_absolute()) {
        if (!session->context.projectRootPath.empty()) {
            fallback = std::filesystem::path(session->context.projectRootPath) / fallback;
        } else if (!session->assetRoot.empty()) {
            fallback = std::filesystem::path(session->assetRoot) / fallback;
        }
    }
    copyText(buffer, buffer_size, fallback.lexically_normal().generic_string().c_str());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_material_default(CaffeineMaterial* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Assets::MaterialSurface surface;
    surface.name = "New Material";
    surface.valid = true;
    Caffeine::Assets::sanitizeMaterialSurface(surface);
    writeMaterial(surface, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_material_sanitize(CaffeineMaterial* material) {
    if (!material) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Assets::MaterialSurface surface = readMaterial(*material);
    writeMaterial(surface, *material);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_material_load(const char* path, CaffeineMaterial* out) {
    if (!path || path[0] == '\0' || !out) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Assets::MaterialSurface surface;
    if (!Caffeine::Assets::loadMaterialFile(path, surface)) return CAFFEINE_ERROR;
    writeMaterial(surface, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_material_save(const char* path, const CaffeineMaterial* material) {
    if (!path || path[0] == '\0' || !material) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Assets::MaterialSurface surface = readMaterial(*material);
    if (surface.name.empty()) surface.name = "Material";
    if (!Caffeine::Assets::saveMaterialFile(path, surface)) return CAFFEINE_ERROR;
    Caffeine::Assets::MaterialCache::instance().invalidate(path);
    return CAFFEINE_OK;
}

uint32_t caffeine_material_preset_count(void) {
    return static_cast<uint32_t>(Caffeine::Assets::materialPresets().size());
}

CaffeineResult caffeine_material_preset_at(uint32_t index, CaffeineMaterialPresetInfo* info,
                                               CaffeineMaterial* out) {
    if (!info || !out) return CAFFEINE_INVALID_ARGUMENT;
    const auto& presets = Caffeine::Assets::materialPresets();
    if (index >= presets.size()) return CAFFEINE_NOT_FOUND;
    const Caffeine::Assets::MaterialPreset& preset = presets[index];
    std::memset(info, 0, sizeof(*info));
    copyText(info->category, sizeof(info->category), std::string(preset.category).c_str());
    copyText(info->name, sizeof(info->name), std::string(preset.name).c_str());
    writeMaterial(preset.surface, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_apply_material(CaffeineSession* session, CaffeineEntity entityId,
                                                   const char* path) {
    if (!session || !path) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    auto* filter = session->world.get<Caffeine::ECS::MeshFilterComponent>(entity);
    if (!filter) {
        // Applying a material to an empty entity gives it a visible preview
        // mesh instead of failing with no feedback in the editor.
        filter = &session->world.add<Caffeine::ECS::MeshFilterComponent>(entity);
        filter->primitive = Caffeine::ECS::MeshPrimitive::Cube;
    }
    const std::string projectPath = assetToProjectPath(*session, path);
    filter->customMaterialPath = projectPath;
    auto* renderer = session->world.get<Caffeine::ECS::MeshRendererComponent>(entity);
    if (!renderer) {
        renderer = &session->world.add<Caffeine::ECS::MeshRendererComponent>(entity);
    }
    renderer->materialPath = projectPath;
    Caffeine::Assets::MaterialCache::instance().invalidate(projectPath);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_bake_ao(CaffeineSession* session, CaffeineEntity entityId,
                                         uint32_t resolution, uint32_t rays, float maxDistance,
                                         const char* outputDirectory, CaffeineAOBakeResult* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;

    Caffeine::Photon::BakeSettings settings{};
    settings.resolution = resolution == 0 ? 512 : resolution;
    settings.rays = rays == 0 ? 16 : rays;
    settings.maxDistance = maxDistance > 0.0f ? maxDistance : 2.5f;
    settings.useGpu = true;
    if (outputDirectory && outputDirectory[0]) {
        settings.outputDirectory = outputDirectory;
    }

    const auto baked = Caffeine::Photon::bakeAmbientOcclusion(
        session->world, entityOf(*session, entityId), settings,
        session->context.projectRootPath, session->renderDevice.get());

    CaffeineAOBakeResult result{};
    result.ok = baked.ok ? 1 : 0;
    result.used_gpu = baked.usedGpu ? 1 : 0;
    result.covered_texels = baked.coveredTexels;
    result.triangles = baked.triangles;
    copyText(result.orm_path, sizeof(result.orm_path), baked.ormPath.c_str());
    copyText(result.material_path, sizeof(result.material_path), baked.materialPath.c_str());
    copyText(result.error, sizeof(result.error), baked.error.c_str());
    *out = result;
    if (baked.ok) session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_bake_mesh_map(CaffeineSession* session, CaffeineEntity entityId,
                                                CaffeineMeshMapKind kind, uint32_t resolution,
                                                const char* outputPath) {
    if (!session || !outputPath || outputPath[0] == '\0' || resolution < 16 ||
        resolution > 4096) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    auto* filter = session->world.get<Caffeine::ECS::MeshFilterComponent>(entity);
    if (!filter) return CAFFEINE_NOT_FOUND;
    Caffeine::Assets::Mesh3D* mesh = nullptr;
    if (filter->primitive == Caffeine::ECS::MeshPrimitive::Custom) {
        if (!filter->customMeshPath.empty()) {
            mesh = Caffeine::Assets::MeshCache::getInstance().getMesh(
                filter->customMeshPath, session->context.projectRootPath);
        }
    } else {
        mesh = Caffeine::Render::GpuProceduralMeshes::get(filter->primitive);
    }
    if (!mesh || mesh->vertices.empty() || mesh->indices.size() < 3) {
        return CAFFEINE_NOT_FOUND;
    }

    const Caffeine::Mat4 world = Caffeine::Scene::computeWorldMatrix(session->world, entity);
    const Caffeine::Mat4 normalMatrix = world.inverted().transposed();
    Caffeine::Vec3 boundsMin(1e30f, 1e30f, 1e30f);
    Caffeine::Vec3 boundsMax(-1e30f, -1e30f, -1e30f);
    for (const auto& vertex : mesh->vertices) {
        const Caffeine::Vec3 position = world.transformPoint(vertex.position);
        boundsMin.x = std::min(boundsMin.x, position.x);
        boundsMin.y = std::min(boundsMin.y, position.y);
        boundsMin.z = std::min(boundsMin.z, position.z);
        boundsMax.x = std::max(boundsMax.x, position.x);
        boundsMax.y = std::max(boundsMax.y, position.y);
        boundsMax.z = std::max(boundsMax.z, position.z);
    }
    const Caffeine::Vec3 center = (boundsMin + boundsMax) * 0.5f;
    const Caffeine::Vec3 extent = (boundsMax - boundsMin) * 0.5f;
    const auto encode = [](float value) {
        return static_cast<uint8_t>(
            std::clamp(value * 0.5f + 0.5f, 0.0f, 1.0f) * 255.0f + 0.5f);
    };
    const uint32_t idColor =
        (static_cast<uint32_t>(entityId) * 2654435761u) | 0xff000000u;

    Caffeine::Assets::TextureImage image;
    image.width = resolution;
    image.height = resolution;
    image.rgba.assign(static_cast<size_t>(resolution) * resolution * 4, 0);
    image.valid = true;

    for (size_t i = 0; i + 2 < mesh->indices.size(); i += 3) {
        const auto& va = mesh->vertices[mesh->indices[i + 0]];
        const auto& vb = mesh->vertices[mesh->indices[i + 1]];
        const auto& vc = mesh->vertices[mesh->indices[i + 2]];
        const Caffeine::Vec3 a = world.transformPoint(va.position);
        const Caffeine::Vec3 b = world.transformPoint(vb.position);
        const Caffeine::Vec3 c = world.transformPoint(vc.position);
        const Caffeine::Vec2 uv0 = va.texcoord;
        const Caffeine::Vec2 uv1 = vb.texcoord;
        const Caffeine::Vec2 uv2 = vc.texcoord;
        const float minU = std::min({uv0.x, uv1.x, uv2.x});
        const float maxU = std::max({uv0.x, uv1.x, uv2.x});
        const float minV = std::min({uv0.y, uv1.y, uv2.y});
        const float maxV = std::max({uv0.y, uv1.y, uv2.y});
        if (maxU < 0.0f || minU > 1.0f || maxV < 0.0f || minV > 1.0f) continue;
        if (maxU - minU < 1e-6f || maxV - minV < 1e-6f) continue;
        const int x0 = std::max(0, static_cast<int>(std::floor(minU * resolution)) - 1);
        const int x1 = std::min(static_cast<int>(resolution) - 1,
                                static_cast<int>(std::ceil(maxU * resolution)) + 1);
        const int y0 = std::max(0, static_cast<int>(std::floor(minV * resolution)) - 1);
        const int y1 = std::min(static_cast<int>(resolution) - 1,
                                static_cast<int>(std::ceil(maxV * resolution)) + 1);
        const float area = (uv1.x - uv0.x) * (uv2.y - uv0.y) -
                           (uv2.x - uv0.x) * (uv1.y - uv0.y);
        if (std::abs(area) < 1e-9f) continue;
        const float invArea = 1.0f / area;
        for (int y = y0; y <= y1; ++y) {
            const float py = (static_cast<float>(y) + 0.5f) / resolution;
            for (int x = x0; x <= x1; ++x) {
                const float px = (static_cast<float>(x) + 0.5f) / resolution;
                const float w1 = ((px - uv0.x) * (uv2.y - uv0.y) -
                                  (uv2.x - uv0.x) * (py - uv0.y)) *
                                 invArea;
                const float w2 = ((uv1.x - uv0.x) * (py - uv0.y) -
                                  (px - uv0.x) * (uv1.y - uv0.y)) *
                                 invArea;
                const float w0 = 1.0f - w1 - w2;
                if (w0 < -1e-4f || w1 < -1e-4f || w2 < -1e-4f) continue;
                const size_t index = (static_cast<size_t>(y) * resolution + x) * 4;
                if (kind == CAFFEINE_MESH_MAP_NORMAL) {
                    Caffeine::Vec3 normal = normalMatrix.transformVector(
                        va.normal * w0 + vb.normal * w1 + vc.normal * w2);
                    if (normal.lengthSquared() < 1e-8f) continue;
                    normal = normal.normalized();
                    image.rgba[index + 0] = encode(normal.x);
                    image.rgba[index + 1] = encode(normal.y);
                    image.rgba[index + 2] = encode(normal.z);
                    image.rgba[index + 3] = 255;
                } else if (kind == CAFFEINE_MESH_MAP_POSITION) {
                    const Caffeine::Vec3 position = a * w0 + b * w1 + c * w2;
                    image.rgba[index + 0] = encode((position.x - center.x) / std::max(extent.x, 1e-4f));
                    image.rgba[index + 1] = encode((position.y - center.y) / std::max(extent.y, 1e-4f));
                    image.rgba[index + 2] = encode((position.z - center.z) / std::max(extent.z, 1e-4f));
                    image.rgba[index + 3] = 255;
                } else {
                    image.rgba[index + 0] = static_cast<uint8_t>(idColor & 0xff);
                    image.rgba[index + 1] = static_cast<uint8_t>((idColor >> 8) & 0xff);
                    image.rgba[index + 2] = static_cast<uint8_t>((idColor >> 16) & 0xff);
                    image.rgba[index + 3] = 255;
                }
            }
        }
    }
    return Caffeine::Assets::saveTextureImage(outputPath, image) ? CAFFEINE_OK : CAFFEINE_ERROR;
}

CaffeineResult caffeine_session_pick_uv(CaffeineSession* session, CaffeineEntity entityId,
                                         float x, float y, float width, float height, float* u,
                                         float* v) {
    if (!session || !u || !v || width <= 0.0f || height <= 0.0f) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    auto* filter = session->world.get<Caffeine::ECS::MeshFilterComponent>(entity);
    if (!filter) return CAFFEINE_NOT_FOUND;
    Caffeine::Assets::Mesh3D* mesh = nullptr;
    if (filter->primitive == Caffeine::ECS::MeshPrimitive::Custom) {
        if (!filter->customMeshPath.empty()) {
            mesh = Caffeine::Assets::MeshCache::getInstance().getMesh(
                filter->customMeshPath, session->context.projectRootPath);
        }
    } else {
        mesh = Caffeine::Render::GpuProceduralMeshes::get(filter->primitive);
    }
    if (!mesh || mesh->vertices.empty() || mesh->indices.size() < 3) {
        return CAFFEINE_NOT_FOUND;
    }

    const Caffeine::Vec3 focus(session->camera.focus.x, session->camera.focus.y,
                               session->camera.focus.z);
    const float distance = std::max(session->camera.distance, 1.0f);
    const Caffeine::Vec3 eye = Caffeine::Editor::editorCameraPosition(
        session->camera.yaw, session->camera.pitch, distance, focus);
    const Caffeine::Vec3 forward = (focus - eye).normalized();
    Caffeine::Vec3 right = forward.cross(Caffeine::Vec3(0.0f, 1.0f, 0.0f));
    if (right.lengthSquared() < 1e-8f) right = Caffeine::Vec3(1.0f, 0.0f, 0.0f);
    right = right.normalized();
    const Caffeine::Vec3 up = right.cross(forward).normalized();
    const float aspect = width / height;
    const float tangent = std::tan(1.0472f * 0.5f);
    const float nx = (2.0f * x / width - 1.0f) * tangent * aspect;
    const float ny = (1.0f - 2.0f * y / height) * tangent;
    const Caffeine::Vec3 direction = (forward + right * nx + up * ny).normalized();

    const Caffeine::Mat4 world = Caffeine::Scene::computeWorldMatrix(session->world, entity);
    float nearest = std::numeric_limits<float>::max();
    Caffeine::Vec2 hitUv{};
    bool hit = false;
    for (size_t i = 0; i + 2 < mesh->indices.size(); i += 3) {
        const auto& va = mesh->vertices[mesh->indices[i + 0]];
        const auto& vb = mesh->vertices[mesh->indices[i + 1]];
        const auto& vc = mesh->vertices[mesh->indices[i + 2]];
        const Caffeine::Vec3 a = world.transformPoint(va.position);
        const Caffeine::Vec3 b = world.transformPoint(vb.position);
        const Caffeine::Vec3 c = world.transformPoint(vc.position);
        const Caffeine::Vec3 e1 = b - a;
        const Caffeine::Vec3 e2 = c - a;
        const Caffeine::Vec3 pvec = direction.cross(e2);
        const float det = e1.dot(pvec);
        if (std::abs(det) < 1e-8f) continue;
        const float inv = 1.0f / det;
        const Caffeine::Vec3 tvec = eye - a;
        const float bu = tvec.dot(pvec) * inv;
        if (bu < 0.0f || bu > 1.0f) continue;
        const Caffeine::Vec3 qvec = tvec.cross(e1);
        const float bv = direction.dot(qvec) * inv;
        if (bv < 0.0f || bu + bv > 1.0f) continue;
        const float t = e2.dot(qvec) * inv;
        if (t <= 1e-4f || t >= nearest) continue;
        const float bw = 1.0f - bu - bv;
        nearest = t;
        hitUv = va.texcoord * bw + vb.texcoord * bu + vc.texcoord * bv;
        hit = true;
    }
    if (!hit) return CAFFEINE_NOT_FOUND;
    *u = hitUv.x;
    *v = hitUv.y;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_entity_material(const CaffeineSession* session,
                                                    CaffeineEntity entityId, char* buffer,
                                                    size_t buffer_size) {
    if (!session || !buffer || buffer_size == 0) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = *const_cast<CaffeineSession*>(session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto* filter = mutableSession.world.get<Caffeine::ECS::MeshFilterComponent>(
        entityOf(mutableSession, entityId));
    if (!filter) return CAFFEINE_NOT_FOUND;
    copyText(buffer, buffer_size, filter->customMaterialPath.c_str());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_render_material_preview(
    CaffeineSession* session, const CaffeineMaterial* material, uint32_t size, float yaw_degrees,
    float pitch_degrees, uint8_t* pixels, size_t pixel_bytes) {
    return caffeine_session_render_material_preview_ex(
        session, material, size, yaw_degrees, pitch_degrees, CAFFEINE_PREVIEW_SPHERE, nullptr,
        1.0f, pixels, pixel_bytes);
}

CaffeineResult caffeine_session_render_material_preview_ex(
    CaffeineSession* session, const CaffeineMaterial* material, uint32_t size, float yaw_degrees,
    float pitch_degrees, CaffeinePreviewShape shape, const char* environmentPath, float exposure,
    uint8_t* pixels, size_t pixel_bytes) {
    if (!session || !material || !pixels) return CAFFEINE_INVALID_ARGUMENT;
    const uint32_t previewSize = std::clamp(size, 32u, 1024u);
    const size_t required = static_cast<size_t>(previewSize) * previewSize * 4u;
    if (pixel_bytes < required) return CAFFEINE_INVALID_ARGUMENT;
    const uint32_t sceneWidth = session->renderWidth > 0 ? session->renderWidth : previewSize;
    const uint32_t sceneHeight = session->renderHeight > 0 ? session->renderHeight : previewSize;
    if (!session->ensureRender(sceneWidth, sceneHeight)) return CAFFEINE_ERROR;
    if (!session->materialPreview) {
        session->materialPreview = std::make_unique<Caffeine::Render::MaterialPreviewRenderer>();
        if (!session->materialPreview->init(session->renderDevice.get())) {
            session->materialPreview.reset();
            return CAFFEINE_ERROR;
        }
    }

    Caffeine::Render::MaterialPreviewSettings settings = session->previewLight;
    settings.yawDegrees = yaw_degrees;
    settings.pitchDegrees = pitch_degrees;
    settings.showFloor = true;
    settings.probeResolution = 128;
    settings.environmentExposure = std::max(exposure, 0.0f);
    settings.subject = shape == CAFFEINE_PREVIEW_CUBE
                           ? Caffeine::Render::MaterialPreviewSubject::Cube
                           : shape == CAFFEINE_PREVIEW_PLANE
                                 ? Caffeine::Render::MaterialPreviewSubject::Plane
                                 : Caffeine::Render::MaterialPreviewSubject::Sphere;
    if (environmentPath) settings.environmentPath = environmentPath;

    Caffeine::RHI::CommandBuffer* command = session->renderDevice->beginOffscreen();
    if (!command) return CAFFEINE_ERROR;
    const Caffeine::Assets::MaterialSurface surface = readMaterial(*material);
    const bool rendered = session->materialPreview->render(
        command, surface, previewSize, settings, session->context.projectRootPath);
    session->renderDevice->endOffscreen(command);
    if (!rendered || !session->materialPreview->colorTexture()) return CAFFEINE_ERROR;
    std::vector<Caffeine::u8> readback;
    if (!session->renderDevice->readTexture(session->materialPreview->colorTexture(), readback) ||
        readback.size() < required) {
        return CAFFEINE_ERROR;
    }
    std::memcpy(pixels, readback.data(), required);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_material_preview_light(
    CaffeineSession* session, float sun_yaw_degrees, float sun_elevation_degrees,
    float sun_intensity, int shadows) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->previewLight.sunYawDegrees = sun_yaw_degrees;
    session->previewLight.sunElevationDegrees = std::clamp(sun_elevation_degrees, 2.0f, 89.0f);
    session->previewLight.sunIntensity = std::clamp(sun_intensity, 0.0f, 8.0f);
    session->previewLight.shadows = shadows != 0;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_render_material_preview_begin(
    CaffeineSession* session, const CaffeineMaterial* material, uint32_t size, float yaw_degrees,
    float pitch_degrees, CaffeinePreviewShape shape, const char* environmentPath, float exposure) {
    if (!session || !material) return CAFFEINE_INVALID_ARGUMENT;
    if (session->previewPending) return CAFFEINE_ERROR;
    const uint32_t previewSize = std::clamp(size, 32u, 1024u);
    const uint32_t sceneWidth = session->renderWidth > 0 ? session->renderWidth : previewSize;
    const uint32_t sceneHeight = session->renderHeight > 0 ? session->renderHeight : previewSize;
    if (!session->ensureRender(sceneWidth, sceneHeight)) return CAFFEINE_ERROR;
    if (!session->materialPreview) {
        session->materialPreview = std::make_unique<Caffeine::Render::MaterialPreviewRenderer>();
        if (!session->materialPreview->init(session->renderDevice.get())) {
            session->materialPreview.reset();
            return CAFFEINE_ERROR;
        }
    }
    Caffeine::Render::MaterialPreviewSettings settings = session->previewLight;
    settings.yawDegrees = yaw_degrees;
    settings.pitchDegrees = pitch_degrees;
    settings.showFloor = true;
    settings.probeResolution = 128;
    settings.environmentExposure = std::max(exposure, 0.0f);
    settings.subject = shape == CAFFEINE_PREVIEW_CUBE
                           ? Caffeine::Render::MaterialPreviewSubject::Cube
                           : shape == CAFFEINE_PREVIEW_PLANE
                                 ? Caffeine::Render::MaterialPreviewSubject::Plane
                                 : Caffeine::Render::MaterialPreviewSubject::Sphere;
    if (environmentPath) settings.environmentPath = environmentPath;
    Caffeine::RHI::CommandBuffer* command = session->renderDevice->beginOffscreen();
    if (!command) return CAFFEINE_ERROR;
    const Caffeine::Assets::MaterialSurface surface = readMaterial(*material);
    const bool rendered = session->materialPreview->render(
        command, surface, previewSize, settings, session->context.projectRootPath);
    session->renderDevice->endOffscreen(command);
    if (!rendered || !session->materialPreview->colorTexture()) return CAFFEINE_ERROR;

    SDL_GPUDevice* device = session->renderDevice->nativeDevice();
    if (!device) return CAFFEINE_ERROR;
    session->releasePreviewReadback();
    const Uint32 requiredBytes = previewSize * previewSize * 4u;
    SDL_GPUTransferBufferCreateInfo info{};
    info.usage = SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD;
    info.size = requiredBytes;
    session->previewTransfer = SDL_CreateGPUTransferBuffer(device, &info);
    if (!session->previewTransfer) return CAFFEINE_ERROR;
    SDL_GPUCommandBuffer* readbackCommand = SDL_AcquireGPUCommandBuffer(device);
    if (!readbackCommand) {
        session->releasePreviewReadback();
        return CAFFEINE_ERROR;
    }
    SDL_GPUCopyPass* copy = SDL_BeginGPUCopyPass(readbackCommand);
    SDL_GPUTextureRegion source{};
    source.texture = session->materialPreview->colorTexture()->handle;
    source.w = previewSize;
    source.h = previewSize;
    source.d = 1;
    SDL_GPUTextureTransferInfo destination{};
    destination.transfer_buffer = session->previewTransfer;
    destination.pixels_per_row = previewSize;
    destination.rows_per_layer = previewSize;
    SDL_DownloadFromGPUTexture(copy, &source, &destination);
    SDL_EndGPUCopyPass(copy);
    session->previewFence = SDL_SubmitGPUCommandBufferAndAcquireFence(readbackCommand);
    if (!session->previewFence) {
        SDL_WaitForGPUIdle(device);
        session->releasePreviewReadback();
        return CAFFEINE_ERROR;
    }
    session->previewSize = previewSize;
    session->previewPending = true;
    return CAFFEINE_OK;
}

CaffeineRenderState caffeine_session_render_material_preview_poll(CaffeineSession* session,
                                                                 uint8_t* pixels,
                                                                 size_t pixelBytes) {
    if (!session || !session->previewPending) return CAFFEINE_RENDER_IDLE;
    if (!pixels) return CAFFEINE_RENDER_FAILED;
    const size_t required = static_cast<size_t>(session->previewSize) * session->previewSize * 4u;
    if (pixelBytes < required) return CAFFEINE_RENDER_FAILED;
    SDL_GPUDevice* device = session->renderDevice->nativeDevice();
    if (!device || !SDL_QueryGPUFence(device, session->previewFence)) {
        return CAFFEINE_RENDER_PENDING;
    }
    const void* mapped = SDL_MapGPUTransferBuffer(device, session->previewTransfer, false);
    if (!mapped) {
        session->releasePreviewReadback();
        return CAFFEINE_RENDER_FAILED;
    }
    std::memcpy(pixels, mapped, required);
    SDL_UnmapGPUTransferBuffer(device, session->previewTransfer);
    session->releasePreviewReadback();
    return CAFFEINE_RENDER_READY;
}

CaffeineResult caffeine_texture_generate_map(const char* source_path, const char* output_path,
                                                 CaffeineTextureMapKind kind, float strength,
                                                 int directx, int wrap, float min_value,
                                                 float max_value, int invert, uint32_t radius) {
    if (!source_path || source_path[0] == '\0' || !output_path || output_path[0] == '\0') {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    Caffeine::Assets::TextureImage source;
    if (!Caffeine::Assets::loadTextureImage(source_path, source)) return CAFFEINE_ERROR;

    Caffeine::Assets::TextureImage result;
    switch (kind) {
        case CAFFEINE_TEXTURE_NORMAL:
            result = Caffeine::Assets::generateNormalFromHeight(source, strength, directx != 0,
                                                                wrap != 0);
            break;
        case CAFFEINE_TEXTURE_AO:
            result = Caffeine::Assets::generateAmbientOcclusion(source, strength, radius,
                                                                wrap != 0);
            break;
        case CAFFEINE_TEXTURE_ROUGHNESS:
        case CAFFEINE_TEXTURE_METALLIC:
        case CAFFEINE_TEXTURE_HEIGHT:
            result = Caffeine::Assets::generateScalarFromAlbedo(
                source, static_cast<Caffeine::Assets::TextureMapKind>(kind), min_value, max_value,
                invert != 0);
            break;
        default:
            return CAFFEINE_INVALID_ARGUMENT;
    }
    if (!result.valid || !Caffeine::Assets::saveTextureImage(output_path, result)) {
        return CAFFEINE_ERROR;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_texture_pack_maps(const char* ao_path, const char* roughness_path,
                                              const char* metallic_path, const char* output_path,
                                              int kind) {    if (!output_path || output_path[0] == '\0') return CAFFEINE_INVALID_ARGUMENT;
    if (kind < 0 || kind > 2) return CAFFEINE_INVALID_ARGUMENT;
    if (!ao_path && !roughness_path && !metallic_path) return CAFFEINE_INVALID_ARGUMENT;

    Caffeine::Assets::TextureImage ao;
    Caffeine::Assets::TextureImage roughness;
    Caffeine::Assets::TextureImage metallic;
    if (ao_path && ao_path[0] && !Caffeine::Assets::loadTextureImage(ao_path, ao)) {
        return CAFFEINE_ERROR;
    }
    if (roughness_path && roughness_path[0] &&
        !Caffeine::Assets::loadTextureImage(roughness_path, roughness)) {
        return CAFFEINE_ERROR;
    }
    if (metallic_path && metallic_path[0] &&
        !Caffeine::Assets::loadTextureImage(metallic_path, metallic)) {
        return CAFFEINE_ERROR;
    }
    const Caffeine::Assets::TextureImage* aoPtr = ao.valid ? &ao : nullptr;
    const Caffeine::Assets::TextureImage* roughnessPtr = roughness.valid ? &roughness : nullptr;
    const Caffeine::Assets::TextureImage* metallicPtr = metallic.valid ? &metallic : nullptr;
    Caffeine::Assets::TextureImage packed = Caffeine::Assets::packMaterialMap(
        aoPtr, roughnessPtr, metallicPtr, static_cast<Caffeine::Assets::TexturePackKind>(kind));
    if (!packed.valid || !Caffeine::Assets::saveTextureImage(output_path, packed)) {
        return CAFFEINE_ERROR;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_texture_save_rgba(const char* output_path, uint32_t width,
                                              uint32_t height, const uint8_t* pixels,
                                              size_t pixel_bytes) {
    if (!output_path || output_path[0] == '\0' || !pixels || width == 0 || height == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const size_t required = static_cast<size_t>(width) * height * 4u;
    if (pixel_bytes < required) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Assets::TextureImage image;
    image.width = width;
    image.height = height;
    image.rgba.assign(pixels, pixels + required);
    image.valid = true;
    return Caffeine::Assets::saveTextureImage(output_path, image) ? CAFFEINE_OK
                                                                   : CAFFEINE_ERROR;
}

CaffeineResult caffeine_texture_save_rgba16(const char* output_path, uint32_t width,
                                                uint32_t height, const uint16_t* pixels,
                                                size_t pixel_bytes) {
    if (!output_path || output_path[0] == '\0' || !pixels || width == 0 || height == 0) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const size_t required = static_cast<size_t>(width) * height * 4u * sizeof(uint16_t);
    if (pixel_bytes < required) return CAFFEINE_INVALID_ARGUMENT;
    return Caffeine::Assets::saveTextureImage16(
               output_path, width, height, reinterpret_cast<const Caffeine::u16*>(pixels))
               ? CAFFEINE_OK
               : CAFFEINE_ERROR;
}

CaffeineResult caffeine_texture_load_thumbnail(const char* input_path, uint32_t maxSize,
                                                uint32_t* width, uint32_t* height,
                                                uint8_t** pixels, size_t* pixelBytes) {
    if (!input_path || input_path[0] == '\0' || !width || !height || !pixels || !pixelBytes) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const uint32_t maxSizeClamped = std::clamp(maxSize, 16u, 512u);
    int sourceWidth = 0;
    int sourceHeight = 0;
    int channels = 0;
    stbi_uc* source = stbi_load(input_path, &sourceWidth, &sourceHeight, &channels, 4);
    bool hdr = false;
    float* sourceHdr = nullptr;
    if (!source) {
        sourceHdr = stbi_loadf(input_path, &sourceWidth, &sourceHeight, &channels, 4);
        hdr = sourceHdr != nullptr;
    }
    if ((!source && !sourceHdr) || sourceWidth <= 0 || sourceHeight <= 0) {
        if (source) stbi_image_free(source);
        if (sourceHdr) stbi_image_free(sourceHdr);
        return CAFFEINE_ERROR;
    }
    const uint32_t longest = static_cast<uint32_t>(std::max(sourceWidth, sourceHeight));
    const uint32_t targetWidth = std::max(
        1u, static_cast<uint32_t>(sourceWidth) * maxSizeClamped / longest);
    const uint32_t targetHeight = std::max(
        1u, static_cast<uint32_t>(sourceHeight) * maxSizeClamped / longest);
    const size_t bytes = static_cast<size_t>(targetWidth) * targetHeight * 4u;
    auto* output = new (std::nothrow) uint8_t[bytes];
    if (!output) {
        if (source) stbi_image_free(source);
        if (sourceHdr) stbi_image_free(sourceHdr);
        return CAFFEINE_ERROR;
    }
    for (uint32_t y = 0; y < targetHeight; ++y) {
        const uint32_t sy = y * static_cast<uint32_t>(sourceHeight) / targetHeight;
        for (uint32_t x = 0; x < targetWidth; ++x) {
            const uint32_t sx = x * static_cast<uint32_t>(sourceWidth) / targetWidth;
            const size_t sourceIndex = (static_cast<size_t>(sy) * sourceWidth + sx) * 4;
            const size_t targetIndex = (static_cast<size_t>(y) * targetWidth + x) * 4;
            if (hdr) {
                for (int channel = 0; channel < 3; ++channel) {
                    const float linear = std::max(sourceHdr[sourceIndex + channel], 0.0f);
                    output[targetIndex + channel] = static_cast<uint8_t>(
                        std::pow(linear, 1.0f / 2.2f) * 255.0f + 0.5f);
                }
                output[targetIndex + 3] = 255;
            } else {
                for (int channel = 0; channel < 4; ++channel) {
                    output[targetIndex + channel] = source[sourceIndex + channel];
                }
            }
        }
    }
    if (source) stbi_image_free(source);
    if (sourceHdr) stbi_image_free(sourceHdr);
    *width = targetWidth;
    *height = targetHeight;
    *pixels = output;
    *pixelBytes = bytes;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_texture_load_rgba(const char* input_path, uint32_t* width,
                                              uint32_t* height, uint8_t** pixels,
                                              size_t* pixel_bytes) {
    if (!input_path || input_path[0] == '\0' || !width || !height || !pixels || !pixel_bytes) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    Caffeine::Assets::TextureImage image;
    if (!Caffeine::Assets::loadTextureImage(input_path, image)) return CAFFEINE_ERROR;
    const size_t bytes = image.rgba.size();
    auto* copy = new (std::nothrow) uint8_t[bytes];
    if (!copy) return CAFFEINE_ERROR;
    std::memcpy(copy, image.rgba.data(), bytes);
    *width = image.width;
    *height = image.height;
    *pixels = copy;
    *pixel_bytes = bytes;
    return CAFFEINE_OK;
}

void caffeine_session_frame_stats(const CaffeineSession* session, CaffeineFrameStats* out) {
    if (!out) return;
    out->delta_time = session ? session->lastDelta : 0.0f;
    out->frame_index = session ? session->frameIndex : 0u;
    out->entity_count = session ? session->world.entityCount() : 0u;
}

}  // extern "C"

// ---------------------------------------------------------------------------------- water

CaffeineResult caffeine_session_set_water(CaffeineSession* session, CaffeineEntity entityId,
                                          const CaffeineWater* water) {
    if (!session || !water) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(*session, entityId);
    // The renderer draws water from the mesh-filter pass, and a material assigned to the entity
    // (a .mat) is the water's material: give the entity the components that carry them.
    if (!session->world.get<Caffeine::ECS::MeshFilterComponent>(entity)) {
        session->world.add<Caffeine::ECS::MeshFilterComponent>(entity).primitive =
            Caffeine::ECS::MeshPrimitive::Custom;
    }
    if (!session->world.get<Caffeine::ECS::MeshRendererComponent>(entity)) {
        session->world.add<Caffeine::ECS::MeshRendererComponent>(entity);
    }
    auto* fluid = session->world.get<Caffeine::ECS::NaturalFluidComponent>(entity);
    if (!fluid) fluid = &session->world.add<Caffeine::ECS::NaturalFluidComponent>(entity);
    fluid->enabled = water->enabled ? 1 : 0;
    fluid->mode = static_cast<uint8_t>(Caffeine::ECS::NaturalFluidMode::RealisticWater);
    fluid->preset = static_cast<uint8_t>(Caffeine::ECS::NaturalFluidPreset::Water);
    fluid->sizeX = std::clamp(water->size_x, 1.0f, 2000.0f);
    fluid->sizeZ = std::clamp(water->size_z, 1.0f, 2000.0f);
    fluid->waterLevel = water->water_level;
    fluid->depth = std::clamp(water->depth, 0.05f, 4000.0f);
    fluid->surfaceResolution = std::clamp(water->resolution, 8u, 512u);
    fluid->timeScale = std::clamp(water->time_scale, 0.0f, 8.0f);
    fluid->albedoR = water->albedo[0];
    fluid->albedoG = water->albedo[1];
    fluid->albedoB = water->albedo[2];
    fluid->albedoA = std::clamp(water->albedo[3], 0.0f, 1.0f);
    fluid->roughness = std::clamp(water->roughness, 0.02f, 1.0f);
    fluid->foamThreshold = water->foam_threshold;
    fluid->seed = water->seed;
    const uint32_t count = std::min<uint32_t>(water->wave_count, CAFFEINE_WATER_MAX_WAVES);
    fluid->customWaveCount = count;
    for (uint32_t i = 0; i < CAFFEINE_WATER_MAX_WAVES; ++i) {
        float* slot = fluid->customWaves[i];
        if (i < count) {
            const CaffeineWaterWave& w = water->waves[i];
            slot[0] = w.dir_x;
            slot[1] = w.dir_z;
            slot[2] = w.wavelength;
            slot[3] = w.amplitude;
            slot[4] = w.steepness;
            slot[5] = w.phase;
        } else {
            for (int k = 0; k < 6; ++k) slot[k] = 0.0f;
        }
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_water(const CaffeineSession* session, CaffeineEntity entityId,
                                      CaffeineWater* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(mutableSession, entityId);
    const auto* fluid = session->world.get<Caffeine::ECS::NaturalFluidComponent>(entity);
    if (!fluid) return CAFFEINE_NOT_FOUND;
    *out = CaffeineWater{};
    out->enabled = fluid->enabled;
    out->size_x = fluid->sizeX;
    out->size_z = fluid->sizeZ;
    out->water_level = fluid->waterLevel;
    out->depth = fluid->depth;
    out->resolution = fluid->surfaceResolution;
    out->time_scale = fluid->timeScale;
    out->albedo[0] = fluid->albedoR;
    out->albedo[1] = fluid->albedoG;
    out->albedo[2] = fluid->albedoB;
    out->albedo[3] = fluid->albedoA;
    out->roughness = fluid->roughness;
    out->foam_threshold = fluid->foamThreshold;
    out->seed = fluid->seed;
    out->wave_count = std::min<uint32_t>(fluid->customWaveCount, CAFFEINE_WATER_MAX_WAVES);
    for (uint32_t i = 0; i < out->wave_count; ++i) {
        const float* slot = fluid->customWaves[i];
        out->waves[i] = {slot[0], slot[1], slot[2], slot[3], slot[4], slot[5]};
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_water_height(const CaffeineSession* session,
                                             CaffeineEntity entityId, float x, float z,
                                             float* out_height) {
    if (!session || !out_height) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(const_cast<CaffeineSession&>(*session), entityId)) return CAFFEINE_NOT_FOUND;
    const auto* world = Caffeine::Scene::naturalFluidWorldFor(
        const_cast<Caffeine::ECS::World&>(session->world), entityId);
    if (!world) return CAFFEINE_NOT_FOUND;
    *out_height = world->surfaceHeight(x, z);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_water_depth(CaffeineSession* session, CaffeineEntity entityId,
                                                const CaffeineWaterDepth* depth) {
    if (!session || !depth) return CAFFEINE_INVALID_ARGUMENT;
    if (!std::isfinite(depth->clarity_m) || !std::isfinite(depth->shore_foam_m)) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    auto* fluid =
        session->world.get<Caffeine::ECS::NaturalFluidComponent>(entityOf(*session, entityId));
    if (!fluid) return CAFFEINE_NOT_FOUND;
    fluid->clarity = std::clamp(depth->clarity_m, 0.0f, 200.0f);
    fluid->shoreFoam = std::clamp(depth->shore_foam_m, 0.0f, 10.0f);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_water_depth(const CaffeineSession* session, CaffeineEntity entityId,
                                            CaffeineWaterDepth* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto* fluid = mutableSession.world.get<Caffeine::ECS::NaturalFluidComponent>(
        entityOf(mutableSession, entityId));
    if (!fluid) return CAFFEINE_NOT_FOUND;
    out->clarity_m = fluid->clarity;
    out->shore_foam_m = fluid->shoreFoam;
    return CAFFEINE_OK;
}

namespace {

template <size_t N>
void copyCName(char (&dst)[N], const char* src) {
    std::strncpy(dst, src ? src : "", N - 1);
    dst[N - 1] = '\0';
}

Caffeine::Animation::PhaseShift* phaseShiftFor(CaffeineSession& session, CaffeineEntity entity) {
    if (!entityAlive(session, entity)) return nullptr;
    return session.world.get<Caffeine::Animation::PhaseShift>(Caffeine::ECS::Entity(entity, &session.world));
}

Caffeine::Animation::Rig2DPlayer* rigFor(CaffeineSession& session, CaffeineEntity entity) {
    if (!entityAlive(session, entity)) return nullptr;
    auto* player = session.world.get<Caffeine::Animation::Rig2DPlayer>(Caffeine::ECS::Entity(entity, &session.world));
    if (!player) return nullptr;
    Caffeine::Animation::ensureRig2DLoaded(*player);
    return player;
}

struct TransitionRef {
    Caffeine::FixedString<32> from;
    const Caffeine::Animation::AnimationTransition* transition;
};

/// Any-state transitions first, then each state's transitions in map order. Layers are not included.
std::vector<TransitionRef> collectTransitions(const Caffeine::Animation::PhaseShift& ps) {
    std::vector<TransitionRef> out;
    for (const auto& t : ps.anyStateTransitions) {
        out.push_back({Caffeine::FixedString<32>("Any State"), &t});
    }
    for (const auto& [name, state] : ps.states) {
        for (const auto& t : state.transitions) {
            out.push_back({name, &t});
        }
    }
    return out;
}

}  // namespace

CaffeineResult caffeine_session_phase_shift_counts(const CaffeineSession* session, CaffeineEntity entity,
                                                   CaffeinePhaseShiftCounts* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(const_cast<CaffeineSession&>(*session), entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    out->parameters = static_cast<uint32_t>(ps->parameters.size());
    out->states = static_cast<uint32_t>(ps->states.size());
    out->transitions = static_cast<uint32_t>(collectTransitions(*ps).size());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_parameter(const CaffeineSession* session, CaffeineEntity entity,
                                                      uint32_t index, CaffeinePhaseShiftParameter* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(const_cast<CaffeineSession&>(*session), entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    if (index >= ps->parameters.size()) return CAFFEINE_NOT_FOUND;
    const auto& p = ps->parameters[index];
    copyCName(out->name, p.name.cStr());
    out->kind = static_cast<uint32_t>(p.type);
    switch (p.type) {
        case Caffeine::Animation::ParameterType::Bool:    out->value = p.boolValue ? 1.0f : 0.0f; break;
        case Caffeine::Animation::ParameterType::Float:   out->value = p.floatValue; break;
        case Caffeine::Animation::ParameterType::Int:     out->value = static_cast<float>(p.intValue); break;
        case Caffeine::Animation::ParameterType::Trigger: out->value = p.triggered ? 1.0f : 0.0f; break;
    }
    out->smoothing = p.type == Caffeine::Animation::ParameterType::Float ? p.smoothTime : 0.0f;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_state(const CaffeineSession* session, CaffeineEntity entity,
                                                  uint32_t index, CaffeinePhaseShiftState* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(const_cast<CaffeineSession&>(*session), entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    uint32_t i = 0;
    for (const auto& [name, state] : ps->states) {
        if (i++ != index) continue;
        copyCName(out->name, name.cStr());
        const char* clip = "";
        if (!state.motion.empty()) {
            clip = state.motion.cStr();
        } else if (state.clip) {
            clip = state.clip->name.cStr();
        }
        copyCName(out->clip, clip);
        out->speed = state.speed;
        out->is_current = ps->currentState == name ? 1u : 0u;
        return CAFFEINE_OK;
    }
    return CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_phase_shift_transition(const CaffeineSession* session, CaffeineEntity entity,
                                                       uint32_t index, CaffeinePhaseShiftTransition* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(const_cast<CaffeineSession&>(*session), entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    const auto refs = collectTransitions(*ps);
    if (index >= refs.size()) return CAFFEINE_NOT_FOUND;
    const TransitionRef& ref = refs[index];
    copyCName(out->from, ref.from.cStr());
    copyCName(out->to, ref.transition->toState.cStr());
    out->blend_time = ref.transition->blendTime;
    out->has_exit_time = ref.transition->hasExitTime ? 1u : 0u;
    out->condition_count = static_cast<uint32_t>(ref.transition->conditions.size());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_condition(const CaffeineSession* session, CaffeineEntity entity,
                                                      uint32_t transition_index, uint32_t index,
                                                      CaffeinePhaseShiftCondition* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(const_cast<CaffeineSession&>(*session), entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    const auto refs = collectTransitions(*ps);
    if (transition_index >= refs.size()) return CAFFEINE_NOT_FOUND;
    const auto& conditions = refs[transition_index].transition->conditions;
    if (index >= conditions.size()) return CAFFEINE_NOT_FOUND;
    const auto& c = conditions[index];
    copyCName(out->parameter, c.parameterName.cStr());
    out->op = static_cast<uint32_t>(c.op);
    // Condition values share a union: read the one the parameter type uses.
    const auto* p = ps->findParameter(c.parameterName);
    const bool isFloat = p && p->type == Caffeine::Animation::ParameterType::Float;
    out->value = isFloat ? c.floatValue : static_cast<float>(c.intValue);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_set_float(CaffeineSession* session, CaffeineEntity entity,
                                                      uint32_t index, float value) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(*session, entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    if (index >= ps->parameters.size()) return CAFFEINE_NOT_FOUND;
    if (ps->parameters[index].type != Caffeine::Animation::ParameterType::Float) return CAFFEINE_INVALID_ARGUMENT;
    ps->setFloat(ps->parameters[index].name.cStr(), value);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_set_smoothing(CaffeineSession* session, CaffeineEntity entity,
                                                          uint32_t index, float seconds) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(*session, entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    if (index >= ps->parameters.size()) return CAFFEINE_NOT_FOUND;
    if (ps->parameters[index].type != Caffeine::Animation::ParameterType::Float) return CAFFEINE_INVALID_ARGUMENT;
    ps->setSmoothing(ps->parameters[index].name.cStr(), seconds);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_add(CaffeineSession* session, CaffeineEntity entity) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entity)) return CAFFEINE_NOT_FOUND;
    const auto ecsEntity = Caffeine::ECS::Entity(entity, &session->world);
    if (!session->world.has<Caffeine::Animation::PhaseShift>(ecsEntity)) {
        session->world.add<Caffeine::Animation::PhaseShift>(ecsEntity, Caffeine::Animation::PhaseShift{});
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_add_parameter(CaffeineSession* session, CaffeineEntity entity,
                                                          const char* name, uint32_t kind) {
    if (!session || !name) return CAFFEINE_INVALID_ARGUMENT;
    const std::string text(name);
    if (text.empty() || text.size() > 31 || kind > 3) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(*session, entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    if (ps->findParameter(Caffeine::FixedString<32>(text.c_str()))) return CAFFEINE_INVALID_ARGUMENT;
    ps->addParameter(text.c_str(), static_cast<Caffeine::Animation::ParameterType>(kind));
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_phase_shift_remove_parameter(CaffeineSession* session, CaffeineEntity entity,
                                                             uint32_t index) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    auto* ps = phaseShiftFor(*session, entity);
    if (!ps) return CAFFEINE_NOT_FOUND;
    if (index >= ps->parameters.size()) return CAFFEINE_NOT_FOUND;
    ps->parameters.erase(ps->parameters.begin() + static_cast<std::ptrdiff_t>(index));
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_attach(CaffeineSession* session, CaffeineEntity entity, const char* rig_path) {
    if (!session || !rig_path) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entity)) return CAFFEINE_NOT_FOUND;
    const bool ok = Caffeine::Animation::attachRig2D(session->world,
                                                     Caffeine::ECS::Entity(entity, &session->world), rig_path);
    return ok ? CAFFEINE_OK : CAFFEINE_INVALID_ARGUMENT;
}

CaffeineResult caffeine_session_rig2d_counts(const CaffeineSession* session, CaffeineEntity entity,
                                             CaffeineRig2DCounts* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entity)) return CAFFEINE_NOT_FOUND;
    *out = CaffeineRig2DCounts{};
    // No rig attached (or it failed to load) is a valid answer: every count stays zero.
    auto* player = rigFor(mutableSession, entity);
    if (!player || !player->rigValid) return CAFFEINE_OK;
    out->bones = player->rig.skeleton.boneCount();
    out->vertices = static_cast<uint32_t>(player->rig.vertices.size());
    out->triangles = static_cast<uint32_t>(player->rig.indices.size() / 3);
    out->parameters = static_cast<uint32_t>(player->rig.parameters.size());
    out->bindings = static_cast<uint32_t>(player->rig.bindings.size());
    out->loaded = 1;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_bone(const CaffeineSession* session, CaffeineEntity entity, uint32_t index,
                                           CaffeineRig2DBone* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* player = rigFor(const_cast<CaffeineSession&>(*session), entity);
    if (!player || !player->rigValid) return CAFFEINE_NOT_FOUND;
    if (index >= player->rig.skeleton.boneCount()) return CAFFEINE_NOT_FOUND;
    const auto& bone = player->rig.skeleton.bones[index];
    copyCName(out->name, bone.name.cStr());
    out->parent = bone.parentIndex;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_parameter(const CaffeineSession* session, CaffeineEntity entity,
                                                uint32_t index, CaffeineRig2DParameter* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* player = rigFor(const_cast<CaffeineSession&>(*session), entity);
    if (!player || !player->rigValid) return CAFFEINE_NOT_FOUND;
    if (index >= player->rig.parameters.size()) return CAFFEINE_NOT_FOUND;
    const auto& p = player->rig.parameters[index];
    copyCName(out->name, p.name.cStr());
    out->minimum = p.minValue;
    out->default_value = p.defaultValue;
    out->maximum = p.maxValue;
    // The value of the last tick; before the first tick, the default.
    out->value = index < player->values.size() ? player->values[index] : p.defaultValue;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_vertex(const CaffeineSession* session, CaffeineEntity entity, uint32_t index,
                                             CaffeineRig2DVertex* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* player = rigFor(const_cast<CaffeineSession&>(*session), entity);
    if (!player || !player->rigValid) return CAFFEINE_NOT_FOUND;
    if (index >= player->rig.vertices.size()) return CAFFEINE_NOT_FOUND;
    *out = CaffeineRig2DVertex{};
    const auto& influences = player->rig.vertices[index].influences;
    out->influence_count = static_cast<uint32_t>(std::min<size_t>(influences.size(), 4));
    for (uint32_t i = 0; i < out->influence_count; ++i) {
        out->bones[i] = influences[i].bone;
        out->weights[i] = influences[i].weight;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_binding(const CaffeineSession* session, CaffeineEntity entity, uint32_t index,
                                              CaffeineRig2DBinding* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    auto* player = rigFor(const_cast<CaffeineSession&>(*session), entity);
    if (!player || !player->rigValid) return CAFFEINE_NOT_FOUND;
    if (index >= player->rig.bindings.size()) return CAFFEINE_NOT_FOUND;
    const auto& b = player->rig.bindings[index];
    out->parameter = b.parameter;
    out->bone = b.bone;
    out->channel = static_cast<uint32_t>(b.channel);
    out->key_count = static_cast<uint32_t>(b.keys.size());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_rig2d_set_parameter(CaffeineSession* session, CaffeineEntity entity, uint32_t index,
                                                    float value) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    auto* player = rigFor(*session, entity);
    if (!player || !player->rigValid) return CAFFEINE_NOT_FOUND;
    if (index >= player->rig.parameters.size()) return CAFFEINE_NOT_FOUND;
    // Copy what is needed before adding a component: that can move storage and invalidate `player`.
    const std::string name = player->rig.parameters[index].name.cStr();
    const float minimum = player->rig.parameters[index].minValue;
    const float maximum = player->rig.parameters[index].maxValue;
    const float clamped = std::min(std::max(value, minimum), maximum);
    player = nullptr;

    const auto ecsEntity = Caffeine::ECS::Entity(entity, &session->world);
    if (!session->world.has<Caffeine::Animation::PhaseShift>(ecsEntity)) {
        session->world.add<Caffeine::Animation::PhaseShift>(ecsEntity, Caffeine::Animation::PhaseShift{});
    }
    auto* ps = session->world.get<Caffeine::Animation::PhaseShift>(ecsEntity);
    if (!ps) return CAFFEINE_ERROR;
    const auto* existing = ps->findParameter(Caffeine::FixedString<32>(name.c_str()));
    if (existing && existing->type != Caffeine::Animation::ParameterType::Float) return CAFFEINE_INVALID_ARGUMENT;
    if (!existing) ps->addParameter(name.c_str(), Caffeine::Animation::ParameterType::Float);
    ps->setFloat(name.c_str(), clamped);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_micromesh_build(const float* positions, uint32_t vertex_count,
                                        const uint32_t* indices, uint32_t index_count,
                                        CaffeineMicromeshStats* out_stats, uint8_t** out_bytes,
                                        size_t* out_size) {
    if (!positions || !indices || !out_bytes || !out_size || vertex_count == 0 || index_count < 3) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    std::vector<Caffeine::Vec3> points(vertex_count);
    for (uint32_t i = 0; i < vertex_count; ++i) {
        points[i] = Caffeine::Vec3(positions[i * 3], positions[i * 3 + 1], positions[i * 3 + 2]);
    }
    const std::vector<uint32_t> triangles(indices, indices + index_count);
    const Caffeine::Micromesh::Data data = Caffeine::Micromesh::build(points, triangles);
    if (data.clusters.empty()) return CAFFEINE_ERROR;
    const std::vector<uint8_t> bytes = Caffeine::Micromesh::serialize(data);
    auto* copy = new (std::nothrow) uint8_t[bytes.size()];
    if (!copy) return CAFFEINE_ERROR;
    std::memcpy(copy, bytes.data(), bytes.size());
    *out_bytes = copy;
    *out_size = bytes.size();
    if (out_stats) {
        *out_stats = CaffeineMicromeshStats{};
        out_stats->source_triangles = data.sourceTriangles;
        out_stats->clusters = static_cast<uint32_t>(data.clusters.size());
        out_stats->levels = data.levelCount;
        for (const auto& c : data.clusters) {
            if (c.parentError >= Caffeine::Micromesh::kRootError) ++out_stats->root_clusters;
            out_stats->max_cluster_triangles = std::max(out_stats->max_cluster_triangles, c.triangleCount);
            out_stats->max_error = std::max(out_stats->max_error, c.error);
        }
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_render_stats(const CaffeineSession* session,
                                             CaffeineRenderStats* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineRenderStats{};
    if (!session->sceneRenderer) return CAFFEINE_OK;
    const auto& stats = session->sceneRenderer->lastFrameStats();
    out->triangles = stats.triangles;
    out->meshes = stats.meshesGathered;
    out->frustum_culled = stats.frustumCulled;
    out->draw_calls = stats.drawCalls;
    out->instanced_draw_calls = stats.instancedDrawCalls;
    out->gather_ms = stats.gatherMs;
    out->shadows_ms = stats.shadowsMs;
    out->opaque_ms = stats.opaqueMs;
    out->translucent_ms = stats.translucentMs;
    out->total_ms = stats.totalMs;
    out->gpu_water_draws = stats.gpuWaterDraws;
    out->micromesh_draws = stats.micromeshDraws;
    out->shadow_draws = stats.shadowDraws;
    out->shadow_draws_culled = stats.shadowDrawsCulled;
    if (session->renderDevice) {
        const auto caps = session->renderDevice->capabilities();
        out->indirect_draw = caps.indirectDraw ? 1 : 0;
        out->graphics_storage_buffers = caps.graphicsStorageBuffers ? 1 : 0;
        out->compute_storage_write = caps.computeStorageWrite ? 1 : 0;
        out->mesh_shaders = caps.meshShaders ? 1 : 0;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_micromesh_stats(const CaffeineSession* session,
                                                CaffeineMicromeshFrameStats* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineMicromeshFrameStats{};
    if (!session->sceneRenderer) return CAFFEINE_OK;
    const auto stats = session->sceneRenderer->readMicromeshStats();
    out->draws = stats.draws;
    out->clusters = stats.clusters;
    out->triangles = stats.triangles;
    out->source_triangles = stats.sourceTriangles;
    out->views = stats.views;
    out->arena_used = stats.arenaUsed;
    out->arena_capacity = stats.arenaCapacity;
    out->overflowed = stats.overflowed;
    out->occlusion = stats.occlusionActive ? 1u : 0u;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_photon_stats(const CaffeineSession* session, CaffeinePhotonStats* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeinePhotonStats{};
    if (!session->sceneRenderer) return CAFFEINE_OK;
    const auto stats = session->sceneRenderer->photonStats();
    out->objects = stats.objects;
    out->triangles = stats.triangles;
    out->over_budget = stats.overBudget;
    out->far_enabled = stats.farEnabled;
    out->full_rebuilds = stats.fullRebuilds;
    out->region_rebuilds = stats.regionRebuilds;
    out->last_level_mask = stats.lastLevelMask;
    out->last_regions = stats.lastRegions;
    out->last_update_ms = stats.lastUpdateMs;
    out->target_rebuilds = stats.targetRebuilds;
    out->far_skipped = stats.farSkipped;
    out->far_half_rate = stats.farHalfRate;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_photon_rebuild(CaffeineSession* session) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (session->sceneRenderer) session->sceneRenderer->requestPhotonRebuild();
    return CAFFEINE_OK;
}

// -------------------------------------------------------------------------------- profiler

namespace {

void collectProfileScopes(const Caffeine::Vector<Caffeine::Debug::Profiler::ScopeStats>& all, uint32_t index,
                          uint32_t depth, std::vector<std::pair<uint32_t, uint32_t>>& order) {
    std::vector<uint32_t> children;
    for (uint32_t child = all[index].firstChildIndex; child != Caffeine::Debug::Profiler::kInvalidNode;
         child = all[child].nextSiblingIndex) {
        children.push_back(child);
    }
    // Siblings are linked newest first; the report reads in the order the scopes first ran.
    std::sort(children.begin(), children.end());
    for (uint32_t child : children) {
        order.emplace_back(child, depth);
        collectProfileScopes(all, child, depth + 1, order);
    }
}

}  // namespace

CaffeineResult caffeine_profiler_report(CaffeineProfileScope* out, uint32_t capacity, uint32_t* out_count) {
    if (!out_count || (!out && capacity > 0)) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Vector<Caffeine::Debug::Profiler::ScopeStats> all;
    Caffeine::Debug::Profiler::instance().report(all);
    std::vector<std::pair<uint32_t, uint32_t>> order;
    if (all.size() > 0) collectProfileScopes(all, 0, 0, order);
    *out_count = static_cast<uint32_t>(order.size());
    for (uint32_t i = 0; i < capacity && i < order.size(); ++i) {
        const auto& stats = all[order[i].first];
        CaffeineProfileScope& scope = out[i];
        scope = CaffeineProfileScope{};
        std::strncpy(scope.name, stats.name ? stats.name : "", sizeof(scope.name) - 1);
        scope.depth = order[i].second;
        scope.calls = static_cast<uint32_t>(std::min<uint64_t>(stats.callCount, 0xFFFFFFFFull));
        scope.last_ms = static_cast<float>(stats.lastMs);
        scope.avg_ms = static_cast<float>(stats.avgMs);
        scope.max_ms = static_cast<float>(stats.maxMs);
        scope.self_ms = static_cast<float>(stats.avgSelfMs);
        scope.recent_avg_ms = static_cast<float>(stats.recentAvgMs);
        scope.recent_max_ms = static_cast<float>(stats.recentMaxMs);
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_profiler_reset(void) {
    Caffeine::Debug::Profiler::instance().reset();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_profiler_set_gpu_timing(int32_t enabled) {
    Caffeine::Debug::Profiler::instance().setGpuTiming(enabled != 0);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_profiler_gpu_timing(int32_t* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    *out = Caffeine::Debug::Profiler::instance().gpuTiming() ? 1 : 0;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_system_metrics(CaffeineSystemMetrics* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineSystemMetrics{};
    const Caffeine::Debug::MachineMetrics m = Caffeine::Debug::sampleMachineMetrics();
    out->cpu_core_count = m.cpuCoreCount;
    for (uint32_t i = 0; i < m.cpuCoreCount && i < CAFFEINE_MAX_CPU_CORES; ++i) {
        out->cpu_core_percent[i] = m.cpuCorePercent[i];
    }
    out->cpu_total_percent = m.cpuTotalPercent;
    out->process_cpu_percent = m.processCpuPercent;
    out->ram_process_mib = m.ramProcessMiB;
    out->ram_used_mib = m.ramUsedMiB;
    out->ram_total_mib = m.ramTotalMiB;
    out->gpu_busy_percent = m.gpuBusyPercent;
    out->vram_used_mib = m.vramUsedMiB;
    out->vram_total_mib = m.vramTotalMiB;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_weather_state(const CaffeineSession* session, CaffeineWeatherState* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineWeatherState{};
    if (!session->sceneRenderer) return CAFFEINE_OK;
    const auto& lightning = session->sceneRenderer->lightning();
    out->flash = lightning.flash;
    out->bolt = lightning.bolt;
    out->gust = session->sceneRenderer->weatherWindGust();
    out->clock_s = session->sceneRenderer->weatherClock();
    out->lightning_active = session->sceneRenderer->lightningActive() ? 1 : 0;
    out->strike_distance_m = lightning.strike.distance;
    out->strike_azimuth_rad = lightning.strike.azimuth;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_poll_thunder(CaffeineSession* session, CaffeineThunderEvent* out, uint32_t capacity,
                                             uint32_t* out_count) {
    if (!session || !out_count || (!out && capacity > 0)) return CAFFEINE_INVALID_ARGUMENT;
    *out_count = 0;
    if (!session->sceneRenderer) return CAFFEINE_OK;
    // The renderer hands its thunder to the session each frame (the weather's sound reads it too): this drains what
    // has waited since the last call.
    const uint32_t found = static_cast<uint32_t>(std::min<size_t>(capacity, session->thunderQueue.size()));
    for (uint32_t i = 0; i < found; ++i) {
        const auto& event = session->thunderQueue[i];
        out[i].distance_m = event.distance;
        out[i].azimuth_rad = event.azimuth;
        out[i].volume = event.volume;
        out[i].arrival_s = event.arrival;
    }
    session->thunderQueue.erase(session->thunderQueue.begin(), session->thunderQueue.begin() + found);
    *out_count = found;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_audio_state(const CaffeineSession* session, CaffeineAudioState* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineAudioState{};
    if (session->sceneRenderer) {
        out->enabled = session->sceneRenderer->weather().audio ? 1 : 0;
        out->volume = session->sceneRenderer->weather().audioVolume;
    }
    if (session->audio) out->device_ready = session->audio->ready() ? 1 : 0;
    if (session->weatherAudio) {
        out->rain_level = session->weatherAudio->rainLevel();
        out->wind_level = session->weatherAudio->windLevel();
        out->rain_playing = session->weatherAudio->rainPlaying() ? 1 : 0;
        out->wind_playing = session->weatherAudio->windPlaying() ? 1 : 0;
        out->thunder_heard = session->weatherAudio->thunderHeard();
        out->thunder_played = session->weatherAudio->thunderPlayed();
    }
    // Played by the volumetric mixer: its device, its beds, its claps.
    if (session->volumetricScene && session->volumetricScene->enabled() && session->volumetric) {
        out->device_ready = session->volumetric->deviceOpen() ? 1 : 0;
        out->rain_playing = session->volumetricScene->weatherRainPlaying() ? 1 : 0;
        out->wind_playing = session->volumetricScene->weatherWindPlaying() ? 1 : 0;
        out->thunder_played = session->volumetricScene->thunderPlayed();
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_volumetric_state(const CaffeineSession* session, CaffeineVolumetricState* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineVolumetricState{};
    if (!session->volumetric || !session->volumetricScene) return CAFFEINE_OK;
    const auto& scene = *session->volumetricScene;
    out->enabled = scene.enabled() ? 1 : 0;
    out->device_open = session->volumetric->deviceOpen() ? 1 : 0;
    out->voices = static_cast<uint32_t>(scene.voices().size());
    out->obstacles = scene.obstacleCount();
    out->clips_missing = scene.missingClips();
    const Caffeine::Audio::RoomEstimate room = scene.room();
    out->openness = room.openness;
    out->sky_exposure = room.skyExposure;
    out->rt60_s = room.rt60;
    out->wet = room.wet;
    out->echoes = room.echoCount;
    out->time_s = static_cast<float>(session->volumetric->lock()->time());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_volumetric_voice(const CaffeineSession* session, uint32_t index, CaffeineVolumetricVoice* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = CaffeineVolumetricVoice{};
    if (!session->volumetricScene) return CAFFEINE_INVALID_ARGUMENT;
    const auto voices = session->volumetricScene->voices();
    if (index >= voices.size()) return CAFFEINE_INVALID_ARGUMENT;
    const auto& v = voices[index];
    out->entity = v.entity;
    out->layer = static_cast<int32_t>(v.layer);
    out->loaded = v.loaded ? 1 : 0;
    out->playing = v.playing ? 1 : 0;
    out->distance_m = v.debug.distance;
    out->delay_s = v.debug.delaySeconds;
    out->pitch_ratio = v.debug.pitchRatio;
    out->gain_db = 20.0f * std::log10(std::max(v.debug.gain, 1e-5f));
    out->cutoff_hz = v.debug.cutoffHz;
    out->blocked = v.debug.blocked ? 1 : 0;
    out->diffracted = v.debug.diffracted ? 1 : 0;
    out->dir_x = v.debug.apparentDirection.x;
    out->dir_y = v.debug.apparentDirection.y;
    out->dir_z = v.debug.apparentDirection.z;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_audio_output(CaffeineSession* session, int32_t on) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->volumetricOutput = on != 0;
    if (!session->volumetric) return CAFFEINE_OK;  // opened with the first frame that finds a Volumetric Audio component
    if (on) return session->volumetric->openDevice(session->volumetricDevice) ? CAFFEINE_OK : CAFFEINE_ERROR;
    session->volumetric->closeDevice();
    return CAFFEINE_OK;
}

int32_t caffeine_audio_output_device_count(void) {
    return static_cast<int32_t>(Caffeine::Audio::VolumetricAudio::outputDevices().size());
}

CaffeineResult caffeine_audio_output_device_name(int32_t index, char* buffer, size_t capacity) {
    if (!buffer || capacity == 0) return CAFFEINE_INVALID_ARGUMENT;
    const auto names = Caffeine::Audio::VolumetricAudio::outputDevices();
    if (index < 0 || static_cast<size_t>(index) >= names.size()) return CAFFEINE_INVALID_ARGUMENT;
    const std::string& name = names[static_cast<size_t>(index)];
    const size_t n = std::min(name.size(), capacity - 1);
    std::memcpy(buffer, name.data(), n);
    buffer[n] = '\0';
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_audio_output_device(CaffeineSession* session, int32_t index) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    session->volumetricDevice = index < 0 ? -1 : index;
    if (session->volumetric && session->volumetric->deviceOpen()) {
        return session->volumetric->openDevice(session->volumetricDevice) ? CAFFEINE_OK : CAFFEINE_ERROR;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_volumetric_render(CaffeineSession* session, float* out_stereo, uint32_t frames, uint32_t* written) {
    if (!session || !out_stereo || !written) return CAFFEINE_INVALID_ARGUMENT;
    *written = 0;
    if (!session->volumetric) return CAFFEINE_OK;
    *written = session->volumetric->renderOffline(out_stereo, frames);
    return CAFFEINE_OK;
}

// -------------------------------------------------------------------------------- terrain

namespace {

/// What a terrain mask read needs: the terrain component, its heightmap and its masks.
struct TerrainMaskView {
    const Caffeine::ECS::TerrainComponent* component = nullptr;
    const Caffeine::Terrain::TerrainHeightmap* map = nullptr;
    Caffeine::Terrain::TerrainMasks* masks = nullptr;
    Caffeine::Terrain::TerrainFrame frame;
};

CaffeineResult terrainMaskView(const CaffeineSession* session, CaffeineEntity entityId, TerrainMaskView& out) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(mutableSession, entityId);
    auto& cache = Caffeine::Terrain::TerrainCache::instance();
    out.component = mutableSession.world.get<Caffeine::ECS::TerrainComponent>(entity);
    out.map = cache.heightmapFor(entity);
    out.masks = cache.masksFor(entity);
    if (!out.component || !out.map || out.map->empty() || !out.masks) return CAFFEINE_NOT_FOUND;
    out.frame.heightmap = out.map;
    out.frame.sizeX = out.component->worldSizeX;
    out.frame.sizeZ = out.component->worldSizeZ;
    out.frame.maxHeight = out.component->maxHeight;
    return CAFFEINE_OK;
}

}  // namespace

CaffeineResult caffeine_session_set_terrain_mask(CaffeineSession* session, CaffeineEntity entityId,
                                                 const char* name, uint32_t resolution_x,
                                                 uint32_t resolution_z, const uint8_t* data) {
    if (!name) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    const std::string key(name);
    const Caffeine::ECS::Entity maskEntity = entityOf(*const_cast<CaffeineSession*>(session), entityId);
    auto* maskComponent = const_cast<CaffeineSession*>(session)->world.get<Caffeine::ECS::TerrainComponent>(maskEntity);
    if (!data) {
        if (!view.masks->remove(key)) return CAFFEINE_NOT_FOUND;
    } else if (!view.masks->set(key, resolution_x, resolution_z, data)) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    // Species read masks: the vegetation is resolved again.
    if (maskComponent) Caffeine::Terrain::TerrainCache::instance().commitMaskEdit(maskEntity, *maskComponent);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask_count(const CaffeineSession* session, CaffeineEntity entityId,
                                                   uint32_t* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    *out = view.masks->count();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask_at(const CaffeineSession* session, CaffeineEntity entityId,
                                                uint32_t index, CaffeineTerrainMaskInfo* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    if (index >= view.masks->count()) return CAFFEINE_NOT_FOUND;
    *out = CaffeineTerrainMaskInfo{};
    const std::string name = view.masks->nameAt(index);
    std::snprintf(out->name, sizeof(out->name), "%s", name.c_str());
    out->resolution_x = view.masks->resolutionX(name);
    out->resolution_z = view.masks->resolutionZ(name);
    out->builtin = Caffeine::Terrain::TerrainMasks::isBuiltin(name) ? 1 : 0;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask(const CaffeineSession* session, CaffeineEntity entityId,
                                             const char* name, float x, float z, float* out_value) {
    if (!name || !out_value) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    return view.masks->sample(view.frame, name, x, z, *out_value) ? CAFFEINE_OK : CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_terrain_mask_rect(const CaffeineSession* session, CaffeineEntity entityId,
                                                  const char* name, float x0, float z0, float x1, float z1,
                                                  uint32_t width, uint32_t height, uint8_t* out) {
    if (!name || !out || width == 0 || height == 0) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    return view.masks->rect(view.frame, name, x0, z0, x1, z1, width, height, out) ? CAFFEINE_OK
                                                                                : CAFFEINE_NOT_FOUND;
}

CaffeineResult caffeine_session_terrain_normal(const CaffeineSession* session, CaffeineEntity entityId, float x,
                                               float z, float out_normal[3]) {
    if (!out_normal) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    const Caffeine::Vec3 n = Caffeine::Terrain::TerrainMasks::normalAt(view.frame, x, z);
    out_normal[0] = n.x;
    out_normal[1] = n.y;
    out_normal[2] = n.z;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_biome_check(const char* biome_text, char* error, uint32_t error_size) {
    Caffeine::Terrain::BiomeTable table;
    std::string why;
    if (Caffeine::Terrain::BiomeTable::fromText(biome_text ? biome_text : "", table, &why)) {
        if (error && error_size > 0) error[0] = '\0';
        return CAFFEINE_OK;
    }
    if (error && error_size > 0) std::snprintf(error, error_size, "%s", why.c_str());
    return CAFFEINE_INVALID_ARGUMENT;
}

CaffeineResult caffeine_session_scatter_terrain(const CaffeineSession* session, CaffeineEntity entityId,
                                                uint64_t seed, const CaffeineScatterClass* classes,
                                                uint32_t class_count, const char* biome_text,
                                                const float* region, CaffeineScatterInstance* out,
                                                uint32_t capacity, uint32_t* out_total) {
    using namespace Caffeine;
    if (!classes || class_count == 0 || !out_total || (!out && capacity > 0)) return CAFFEINE_INVALID_ARGUMENT;
    *out_total = 0;
    TerrainMaskView view;
    if (CaffeineResult r = terrainMaskView(session, entityId, view); r != CAFFEINE_OK) return r;
    Terrain::BiomeTable biome;
    if (biome_text && !Terrain::BiomeTable::fromText(biome_text, biome)) return CAFFEINE_INVALID_ARGUMENT;

    Scatter::TerrainScatterRequest request;
    request.seed = seed;
    request.frame = view.frame;
    request.masks = view.masks;
    request.biome = &biome;
    for (uint32_t i = 0; i < class_count; ++i) {
        const CaffeineScatterClass& c = classes[i];
        if (!(c.cell_size > 0.0f) || !(c.radius > 0.0f) || c.variants == 0) return CAFFEINE_INVALID_ARGUMENT;
        Scatter::ScatterClass sc;
        sc.id = c.id;
        sc.priority = c.priority;
        sc.cellSize = c.cell_size;
        sc.radius = c.radius;
        sc.density = std::clamp(c.density, 0.0f, 1.0f);
        sc.minScale = c.min_scale;
        sc.maxScale = std::max(c.max_scale, c.min_scale);
        sc.tiltToNormal = std::clamp(c.tilt_to_normal, 0.0f, 1.0f);
        sc.sink = c.sink;
        sc.tintJitter = std::max(c.tint_jitter, 0.0f);
        sc.variants = c.variants;
        request.classes.push_back(sc);
    }
    if (region) {
        request.x0 = region[0];
        request.z0 = region[1];
        request.x1 = region[2];
        request.z1 = region[3];
    }
    // The classes' cell size bounds the work: refuse a request that would walk millions of cells.
    request.maxInstances = 200000;
    const Scatter::TerrainScatterResult result = Scatter::scatterTerrain(request);
    *out_total = result.total;

    // Terrain-local metres to scene space: the mesh is centred on its entity (see caffeine_session_terrain_height).
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entityOf(mutableSession, entityId));
    const f32 halfX = view.frame.sizeX * 0.5f, halfZ = view.frame.sizeZ * 0.5f;
    const uint32_t count = std::min<uint32_t>(capacity, static_cast<uint32_t>(result.instances.size()));
    for (uint32_t i = 0; i < count; ++i) {
        const Scatter::Instance& in = result.instances[i];
        CaffeineScatterInstance& o = out[i];
        const Vec3 p = world.transformPoint(Vec3(in.position.x - halfX, in.position.y, in.position.z - halfZ));
        // Orientation: the yaw about the object's own up, then up taken to `in.up` by the shortest turn.
        const Vec3 up = in.up.normalized();
        Quat align = Quat::identity();
        const Vec3 axis = Vec3(0.0f, 1.0f, 0.0f).cross(up);
        if (axis.length() > 1e-5f) {
            align = Quat::fromAxisAngle(axis.normalized(), std::acos(std::clamp(up.y, -1.0f, 1.0f)));
        }
        const Quat q = (align * Quat::fromAxisAngle(Vec3(0.0f, 1.0f, 0.0f), in.yaw)).normalized();
        const Vec3 euler = q.toEuler();
        o.class_id = in.classId;
        o.variant = in.variant;
        o.position[0] = p.x;
        o.position[1] = p.y;
        o.position[2] = p.z;
        o.up[0] = up.x;
        o.up[1] = up.y;
        o.up[2] = up.z;
        o.rotation_degrees[0] = euler.x * 57.29577951308232f;
        o.rotation_degrees[1] = euler.y * 57.29577951308232f;
        o.rotation_degrees[2] = euler.z * 57.29577951308232f;
        o.scale = in.scale;
        o.tint[0] = in.tint.x;
        o.tint[1] = in.tint.y;
        o.tint[2] = in.tint.z;
        o.seed = in.seed;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_set_terrain(CaffeineSession* session, CaffeineEntity entityId,
                                            const CaffeineTerrain* terrain, const float* heights,
                                            const uint8_t* splat_rgba) {
    using namespace Caffeine;
    if (!session || !terrain || !heights) return CAFFEINE_INVALID_ARGUMENT;
    if (terrain->resolution_x < 8 || terrain->resolution_z < 8 || terrain->resolution_x > 4097 ||
        terrain->resolution_z > 4097) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(*session, entityId);
    auto* component = session->world.get<ECS::TerrainComponent>(entity);
    if (!component) component = &session->world.add<ECS::TerrainComponent>(entity);
    component->resolutionX = terrain->resolution_x;
    component->resolutionZ = terrain->resolution_z;
    component->worldSizeX = std::clamp(terrain->size_x, 1.0f, 20000.0f);
    component->worldSizeZ = std::clamp(terrain->size_z, 1.0f, 20000.0f);
    component->maxHeight = std::clamp(terrain->max_height, 0.1f, 8000.0f);
    component->castShadows = terrain->cast_shadows != 0;
    // The renderer draws terrains from the mesh-filter pass: give the entity the components it
    // looks for (the terrain mesh itself comes from the terrain cache).
    if (!session->world.get<ECS::MeshFilterComponent>(entity)) {
        session->world.add<ECS::MeshFilterComponent>(entity);
    }
    if (!session->world.get<ECS::MeshRendererComponent>(entity)) {
        session->world.add<ECS::MeshRendererComponent>(entity);
    }
    // Adding components can move the entity's data: fetch the terrain component again.
    component = session->world.get<ECS::TerrainComponent>(entity);
    if (!component) return CAFFEINE_ERROR;

    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session->world, entity);
    Terrain::TerrainHeightmap* map = cache.heightmapFor(entity);
    if (!map) return CAFFEINE_ERROR;
    const size_t count = static_cast<size_t>(terrain->resolution_x) * terrain->resolution_z;
    if (map->heights().size() != count) return CAFFEINE_ERROR;
    for (size_t i = 0; i < count; ++i) map->heights()[i] = std::clamp(heights[i], 0.0f, 1.0f);

    if (splat_rgba) {
        if (Terrain::TerrainSplatmap* splat = cache.splatmapFor(entity)) {
            const u32 sx = splat->resolutionX();
            const u32 sz = splat->resolutionZ();
            const u32 rx = terrain->resolution_x;
            const u32 rz = terrain->resolution_z;
            for (u32 z = 0; z < sz; ++z) {
                for (u32 x = 0; x < sx; ++x) {
                    const u32 gx = std::min(rx - 1, static_cast<u32>(
                        (static_cast<f32>(x) + 0.5f) / static_cast<f32>(sx) * static_cast<f32>(rx)));
                    const u32 gz = std::min(rz - 1, static_cast<u32>(
                        (static_cast<f32>(z) + 0.5f) / static_cast<f32>(sz) * static_cast<f32>(rz)));
                    const uint8_t* p = splat_rgba + (static_cast<size_t>(gz) * rx + gx) * 4;
                    Vec4 w(p[0] / 255.0f, p[1] / 255.0f, p[2] / 255.0f, p[3] / 255.0f);
                    const f32 sum = w.x + w.y + w.z + w.w;
                    if (sum > 1e-5f) {
                        w = Vec4(w.x / sum, w.y / sum, w.z / sum, w.w / sum);
                    } else {
                        w = Vec4(1.0f, 0.0f, 0.0f, 0.0f);
                    }
                    splat->set(x, z, w);
                }
            }
        }
        component->splatRevision++;
    }
    component->dataRevision++;
    cache.syncEntity(session->world, entity);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain(const CaffeineSession* session, CaffeineEntity entityId,
                                        CaffeineTerrain* out) {
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const auto* component = mutableSession.world.get<Caffeine::ECS::TerrainComponent>(
        entityOf(mutableSession, entityId));
    if (!component) return CAFFEINE_NOT_FOUND;
    out->resolution_x = component->resolutionX;
    out->resolution_z = component->resolutionZ;
    out->size_x = component->worldSizeX;
    out->size_z = component->worldSizeZ;
    out->max_height = component->maxHeight;
    out->cast_shadows = component->castShadows ? 1 : 0;
    return CAFFEINE_OK;
}

namespace {

/// Keeps a finished record for undo, oldest dropped first within the memory budget. Returns its id.
uint32_t keepTerrainRecord(CaffeineSession& session, CaffeineSession::TerrainStrokeRecord&& record) {
    const uint32_t id = session.nextTerrainRecord++;
    session.terrainRecordBytes += record.bytes();
    session.terrainRecords[id] = std::move(record);
    session.terrainRecordOrder.push_back(id);
    while (session.terrainRecordBytes > CaffeineSession::kTerrainRecordBudget && session.terrainRecordOrder.size() > 1) {
        const uint32_t oldest = session.terrainRecordOrder.front();
        session.terrainRecordOrder.erase(session.terrainRecordOrder.begin());
        auto it = session.terrainRecords.find(oldest);
        if (it != session.terrainRecords.end()) {
            session.terrainRecordBytes -= std::min(session.terrainRecordBytes, it->second.bytes());
            session.terrainRecords.erase(it);
        }
    }
    return id;
}

/// Ends the open stroke (if any): keeps its record for undo, refreshes the collision mesh and fills `out`.
CaffeineResult endTerrainStroke(CaffeineSession& session, CaffeineTerrainStrokeResult* out) {
    using namespace Caffeine;
    if (out) *out = CaffeineTerrainStrokeResult{};
    auto& slot = session.terrainStroke;
    if (!slot.stroke && !slot.paint && !slot.veg && !slot.mask) return CAFFEINE_NOT_FOUND;
    const CaffeineEntity entityId = slot.entity;
    CaffeineSession::TerrainStrokeRecord kept;
    kept.entity = entityId;
    uint32_t stamps = 0;
    bool empty = true;
    if (slot.mask) {
        kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Mask;
        kept.maskRecord = slot.mask->finish();
        slot.mask.reset();
        stamps = kept.maskRecord.stamps;
        empty = kept.maskRecord.empty();
        if (out) {
            out->stamps = stamps;
            out->tiles_changed = static_cast<uint32_t>(kept.maskRecord.blocks.size());
            out->bytes = kept.maskRecord.bytes();
            out->has_region = kept.maskRecord.region.valid ? 1 : 0;
            out->region_min_x = kept.maskRecord.region.minX;
            out->region_min_z = kept.maskRecord.region.minZ;
            out->region_max_x = kept.maskRecord.region.maxX;
            out->region_max_z = kept.maskRecord.region.maxZ;
        }
        if (!empty && entityAlive(session, entityId)) {
            const ECS::Entity entity = entityOf(session, entityId);
            auto& cache = Terrain::TerrainCache::instance();
            const Terrain::TerrainMasks* masks = cache.masksFor(entity);
            if (auto* component = session.world.get<ECS::TerrainComponent>(entity); component && masks) {
                if (const auto* stored = masks->findStored(kept.maskRecord.mask)) {
                    cache.commitMaskEdit(entity, *component, kept.maskRecord.region, stored->resolutionX, stored->resolutionZ);
                }
            }
        }
    } else if (slot.veg) {
        kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Vegetation;
        kept.vegRecord = slot.veg->finish();
        slot.veg.reset();
        stamps = kept.vegRecord.stamps;
        empty = kept.vegRecord.empty();
        if (out) {
            out->stamps = stamps;
            out->tiles_changed = static_cast<uint32_t>(kept.vegRecord.manual.size() + kept.vegRecord.overrides.size());
            out->bytes = kept.vegRecord.bytes();
            out->has_region = kept.vegRecord.hasChunks ? 1 : 0;
            out->region_min_x = static_cast<uint32_t>(kept.vegRecord.minChunkX);
            out->region_min_z = static_cast<uint32_t>(kept.vegRecord.minChunkZ);
            out->region_max_x = static_cast<uint32_t>(kept.vegRecord.maxChunkX);
            out->region_max_z = static_cast<uint32_t>(kept.vegRecord.maxChunkZ);
        }
        if (!empty && entityAlive(session, entityId)) {
            const ECS::Entity entity = entityOf(session, entityId);
            if (auto* component = session.world.get<ECS::TerrainComponent>(entity)) {
                Terrain::TerrainCache::instance().commitVegetationEdit(entity, *component, kept.vegRecord);
            }
        }
    } else if (slot.paint) {
        kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Layers;
        kept.layerRecord = slot.paint->finish();
        slot.paint.reset();
        slot.layers = nullptr;
        stamps = kept.layerRecord.stamps;
        empty = kept.layerRecord.empty();
        if (out) {
            out->stamps = stamps;
            out->tiles_changed = static_cast<uint32_t>(kept.layerRecord.blocks.size());
            out->bytes = kept.layerRecord.bytes();
            out->has_region = kept.layerRecord.region.valid ? 1 : 0;
            out->region_min_x = kept.layerRecord.region.minX;
            out->region_min_z = kept.layerRecord.region.minZ;
            out->region_max_x = kept.layerRecord.region.maxX;
            out->region_max_z = kept.layerRecord.region.maxZ;
        }
    } else {
        kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Height;
        kept.record = slot.stroke->finish();
        slot.stroke.reset();
        slot.heightmap = nullptr;
        stamps = kept.record.stamps;
        empty = kept.record.empty();
        if (out) {
            out->stamps = stamps;
            out->tiles_changed = static_cast<uint32_t>(kept.record.tiles.size());
            out->bytes = kept.record.bytes();
            out->has_region = kept.record.region.valid ? 1 : 0;
            out->region_min_x = kept.record.region.minX;
            out->region_min_z = kept.record.region.minZ;
            out->region_max_x = kept.record.region.maxX;
            out->region_max_z = kept.record.region.maxZ;
        }
    }
    if (empty) return CAFFEINE_OK;
    if (entityAlive(session, entityId)) {
        const ECS::Entity entity = entityOf(session, entityId);
        if (auto* component = session.world.get<ECS::TerrainComponent>(entity)) {
            if (kept.kind == CaffeineSession::TerrainStrokeRecord::Kind::Height) {
                // The strokes only refreshed the meshes; the coarse collision mesh is rebuilt once, here.
                Terrain::TerrainCache::instance().commitHeightEdit(entity, *component, kept.record.region, true);
            }
        }
    }
    session.context.markDirty();
    const uint32_t id = keepTerrainRecord(session, std::move(kept));
    if (out) out->record = id;
    return CAFFEINE_OK;
}

CaffeineResult applyTerrainRecord(CaffeineSession& session, uint32_t id, bool revert) {
    using namespace Caffeine;
    auto it = session.terrainRecords.find(id);
    if (it == session.terrainRecords.end()) return CAFFEINE_NOT_FOUND;
    if (!entityAlive(session, it->second.entity)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(session, it->second.entity);
    auto* component = session.world.get<ECS::TerrainComponent>(entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    if (session.terrainStroke.stroke || session.terrainStroke.paint || session.terrainStroke.veg || session.terrainStroke.mask) endTerrainStroke(session, nullptr);
    auto& cache = Terrain::TerrainCache::instance();
    CaffeineSession::TerrainStrokeRecord& record = it->second;
    if (record.kind == CaffeineSession::TerrainStrokeRecord::Kind::Spline) {
        auto* heightmap = cache.heightmapFor(entity);
        if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
        Terrain::TerrainLayerMap* layerMap = cache.layerMapFor(entity);
        Terrain::TerrainMasks* masks = cache.masksFor(entity);
        const Terrain::SplineRegions regions =
            revert ? Terrain::revertSpline(record.splineRecord, *heightmap, layerMap, masks)
                   : Terrain::reapplySpline(record.splineRecord, *heightmap, layerMap, masks);
        if (regions.height.valid) cache.commitHeightEdit(entity, *component, regions.height, true);
        if (regions.layers.valid) cache.commitLayerEdit(entity, *component, regions.layers);
        if (!record.splineRecord.mask.empty() && masks) {
            const auto* stored = masks->findStored(record.splineRecord.mask.mask);
            cache.commitMaskEdit(entity, *component, regions.maskWhole ? Terrain::LayerBounds{} : regions.mask, stored ? stored->resolutionX : 0,
                                 stored ? stored->resolutionZ : 0);
        }
        session.context.markDirty();
        return CAFFEINE_OK;
    }
    if (record.kind == CaffeineSession::TerrainStrokeRecord::Kind::Mask) {
        Terrain::TerrainMasks* masks = cache.masksFor(entity);
        if (!masks) return CAFFEINE_NOT_FOUND;
        if (!(revert ? record.maskRecord.applyBefore(*masks) : record.maskRecord.applyAfter(*masks))) return CAFFEINE_ERROR;
        const auto* stored = masks->findStored(record.maskRecord.mask);
        cache.commitMaskEdit(entity, *component, record.maskRecord.whole ? Terrain::LayerBounds{} : record.maskRecord.region,
                             stored ? stored->resolutionX : 0, stored ? stored->resolutionZ : 0);
        session.context.markDirty();
        return CAFFEINE_OK;
    }
    if (record.kind == CaffeineSession::TerrainStrokeRecord::Kind::Vegetation) {
        Terrain::TerrainVegetation* veg = cache.vegetationFor(entity);
        if (!veg) return CAFFEINE_NOT_FOUND;
        if (revert) {
            record.vegRecord.applyBefore(*veg);
        } else {
            record.vegRecord.applyAfter(*veg);
        }
        cache.commitVegetationEdit(entity, *component, record.vegRecord);
        session.context.markDirty();
        return CAFFEINE_OK;
    }
    if (record.kind == CaffeineSession::TerrainStrokeRecord::Kind::Height) {
        auto* heightmap = cache.heightmapFor(entity);
        if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
        const Terrain::TerrainVertexBounds region =
            revert ? record.record.applyBefore(*heightmap) : record.record.applyAfter(*heightmap);
        cache.commitHeightEdit(entity, *component, region, true);
    } else {
        auto* map = cache.layerMapFor(entity);
        auto* palette = cache.paletteFor(entity);
        if (!map || map->empty() || !palette) return CAFFEINE_NOT_FOUND;
        if (record.kind == CaffeineSession::TerrainStrokeRecord::Kind::Palette) {
            // The palette text first (a removal changes the layer count the map's blocks refer to).
            Terrain::TerrainPalette text;
            if (Terrain::TerrainPalette::fromText(revert ? record.paletteBefore : record.paletteAfter, text, nullptr)) {
                *palette = std::move(text);
            }
        }
        Terrain::LayerBounds region;
        if (!record.layerRecord.empty()) {
            region = revert ? record.layerRecord.applyBefore(*map) : record.layerRecord.applyAfter(*map);
        }
        cache.commitLayerEdit(entity, *component, region);
    }
    session.context.markDirty();
    return CAFFEINE_OK;
}

}  // namespace

CaffeineResult caffeine_session_terrain_data_legacy(const CaffeineSession* session, CaffeineEntity entityId,
                                                    int* out_legacy) {
    using namespace Caffeine;
    if (!session || !out_legacy) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(mutableSession, entityId);
    if (!mutableSession.world.get<ECS::TerrainComponent>(entity)) return CAFFEINE_NOT_FOUND;
    *out_legacy = Terrain::TerrainCache::instance().dataFileIsLegacy(entity) ? 1 : 0;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_convert_native(CaffeineSession* session, CaffeineEntity entityId,
                                                       char* out_path, size_t out_path_size) {
    using namespace Caffeine;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(*session, entityId);
    auto* terrain = session->world.get<ECS::TerrainComponent>(entity);
    if (!terrain) return CAFFEINE_NOT_FOUND;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    const std::filesystem::path root(session->context.projectRootPath);
    if (!Terrain::TerrainCache::instance().convertToNative(entity, *terrain, root)) return CAFFEINE_ERROR;
    if (out_path && out_path_size > 0) copyText(out_path, out_path_size, terrain->terrainDataPath);
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_raycast(const CaffeineSession* session, CaffeineEntity entityId,
                                                const double origin[3], const double direction[3],
                                                double out_hit[3]) {
    using namespace Caffeine;
    if (!session || !origin || !direction || !out_hit) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(mutableSession, entityId);
    const auto* terrain = mutableSession.world.get<ECS::TerrainComponent>(entity);
    const auto* heightmap = Terrain::TerrainCache::instance().heightmapFor(entity);
    if (!terrain || !heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entity);
    Vec3 hit;
    if (!Terrain::TerrainSculptor::raycast(
            world, *heightmap, *terrain,
            Vec3(static_cast<f32>(origin[0]), static_cast<f32>(origin[1]), static_cast<f32>(origin[2])),
            Vec3(static_cast<f32>(direction[0]), static_cast<f32>(direction[1]), static_cast<f32>(direction[2])),
            hit)) {
        return CAFFEINE_NOT_FOUND;
    }
    out_hit[0] = hit.x;
    out_hit[1] = hit.y;
    out_hit[2] = hit.z;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_brush_outline(const CaffeineSession* session, CaffeineEntity entityId,
                                                      const double center[3], float radius_m, uint32_t segments,
                                                      float* out_xyz) {
    using namespace Caffeine;
    if (!session || !center || !out_xyz || segments < 3 || segments > 512 || !(radius_m > 0.0f)) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(mutableSession, entityId);
    const auto* terrain = mutableSession.world.get<ECS::TerrainComponent>(entity);
    const auto* heightmap = Terrain::TerrainCache::instance().heightmapFor(entity);
    if (!terrain || !heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entity);
    const Vec3 local = world.inverted().transformPoint(
        Vec3(static_cast<f32>(center[0]), static_cast<f32>(center[1]), static_cast<f32>(center[2])));
    const f32 halfX = terrain->worldSizeX * 0.5f, halfZ = terrain->worldSizeZ * 0.5f;
    for (uint32_t i = 0; i < segments; ++i) {
        const f32 angle = 6.2831853f * static_cast<f32>(i) / static_cast<f32>(segments);
        const f32 x = local.x + radius_m * std::cos(angle);
        const f32 z = local.z + radius_m * std::sin(angle);
        const f32 u = std::clamp((x + halfX) / terrain->worldSizeX, 0.0f, 1.0f);
        const f32 v = std::clamp((z + halfZ) / terrain->worldSizeZ, 0.0f, 1.0f);
        const f32 y = heightmap->sampleBilinear(u, v) * terrain->maxHeight + 0.05f;
        const Vec3 point = world.transformPoint(Vec3(x, y, z));
        out_xyz[i * 3] = point.x;
        out_xyz[i * 3 + 1] = point.y;
        out_xyz[i * 3 + 2] = point.z;
    }
    return CAFFEINE_OK;
}

namespace {

void copyBrushText(char* out, size_t size, const std::string& text) {
    std::snprintf(out, size, "%s", text.c_str());
}

void presetToC(const Caffeine::Terrain::BrushPreset& preset, CaffeineBrushPreset& out) {
    using namespace Caffeine::Terrain;
    std::memset(&out, 0, sizeof(out));
    copyBrushText(out.name, sizeof(out.name), preset.name);
    copyBrushText(out.category, sizeof(out.category), preset.category);
    out.stamp_kind = static_cast<int32_t>(preset.source);
    copyBrushText(out.stamp, sizeof(out.stamp), preset.stamp);
    out.stamp_size = preset.stampSize;
    const StrokeBrush& b = preset.brush;
    out.mode = static_cast<int32_t>(b.mode);
    out.radius_m = b.radiusM;
    out.strength = b.strength;
    out.spacing_m = b.spacingM;
    out.falloff = static_cast<int32_t>(b.falloff);
    out.rotation_degrees = b.rotationDegrees;
    out.target_height_m = b.targetHeightM;
    out.seed = b.seed;
    out.signed_stamp = b.signedStamp ? 1 : 0;
    out.step_m = b.stepM;
    out.talus_degrees = b.talusDegrees;
    out.iterations = b.iterations;
    out.droplets = b.droplets;
    out.offset_x = b.offsetX;
    out.offset_z = b.offsetZ;
    out.position_jitter = b.positionJitter;
    out.rotation_jitter_degrees = b.rotationJitterDegrees;
    out.size_jitter = b.sizeJitter;
    out.opacity_jitter = b.opacityJitter;
    out.symmetry = static_cast<int32_t>(b.symmetry);
    out.radial_count = b.radialCount;
    out.symmetry_center_x = b.symmetryCenterX;
    out.symmetry_center_z = b.symmetryCenterZ;
    out.pressure_to_strength = b.pressureToStrength;
    out.protect_count = static_cast<uint32_t>(std::min<size_t>(b.protect.size(), CAFFEINE_BRUSH_PROTECT_MAX));
    for (uint32_t i = 0; i < out.protect_count; ++i) {
        copyBrushText(out.protect[i].mask, sizeof(out.protect[i].mask), b.protect[i].mask);
        out.protect[i].rise0 = b.protect[i].rise0;
        out.protect[i].rise1 = b.protect[i].rise1;
        out.protect[i].fall1 = b.protect[i].fall1;
        out.protect[i].fall0 = b.protect[i].fall0;
    }
}

Caffeine::Terrain::BrushPreset presetFromC(const CaffeineBrushPreset& in) {
    using namespace Caffeine::Terrain;
    BrushPreset preset;
    auto text = [](const char* chars, size_t max) { return std::string(chars, strnlen(chars, max)); };
    preset.name = text(in.name, sizeof(in.name));
    preset.category = text(in.category, sizeof(in.category));
    preset.source = static_cast<StampSource>(std::clamp(in.stamp_kind, 0, 2));
    preset.stamp = text(in.stamp, sizeof(in.stamp));
    preset.stampSize = std::clamp(in.stamp_size, 4u, 1024u);
    StrokeBrush& b = preset.brush;
    b.mode = static_cast<TerrainBrushMode>(std::clamp(in.mode, 0, 15));
    b.radiusM = std::clamp(in.radius_m, 0.05f, 2000.0f);
    b.strength = std::max(in.strength, 0.0f);
    b.spacingM = std::max(in.spacing_m, 0.0f);
    b.falloff = static_cast<FalloffCurve>(std::clamp(in.falloff, 0, 3));
    b.rotationDegrees = in.rotation_degrees;
    b.targetHeightM = in.target_height_m;
    b.seed = in.seed;
    b.signedStamp = in.signed_stamp != 0;
    b.stepM = in.step_m;
    b.talusDegrees = in.talus_degrees;
    b.iterations = in.iterations;
    b.droplets = in.droplets;
    b.offsetX = in.offset_x;
    b.offsetZ = in.offset_z;
    b.positionJitter = std::clamp(in.position_jitter, 0.0f, 4.0f);
    b.rotationJitterDegrees = std::clamp(in.rotation_jitter_degrees, 0.0f, 360.0f);
    b.sizeJitter = std::clamp(in.size_jitter, 0.0f, 1.9f);
    b.opacityJitter = std::clamp(in.opacity_jitter, 0.0f, 1.0f);
    b.symmetry = static_cast<Symmetry>(std::clamp(in.symmetry, 0, 4));
    b.radialCount = std::clamp(in.radial_count, 2u, 16u);
    b.symmetryCenterX = in.symmetry_center_x;
    b.symmetryCenterZ = in.symmetry_center_z;
    b.pressureToStrength = std::clamp(in.pressure_to_strength, 0.0f, 1.0f);
    for (uint32_t i = 0; i < std::min<uint32_t>(in.protect_count, CAFFEINE_BRUSH_PROTECT_MAX); ++i) {
        BiomeTerm term;
        term.mask = text(in.protect[i].mask, sizeof(in.protect[i].mask));
        term.rise0 = in.protect[i].rise0;
        term.rise1 = in.protect[i].rise1;
        term.fall1 = in.protect[i].fall1;
        term.fall0 = in.protect[i].fall0;
        b.protect.push_back(term);
    }
    return preset;
}

}  // namespace

uint32_t caffeine_terrain_brush_count(void) {
    return static_cast<uint32_t>(Caffeine::Terrain::builtinBrushes().size());
}

CaffeineResult caffeine_terrain_brush_at(uint32_t index, CaffeineBrushPreset* out) {
    if (!out) return CAFFEINE_INVALID_ARGUMENT;
    const auto& brushes = Caffeine::Terrain::builtinBrushes();
    if (index >= brushes.size()) return CAFFEINE_NOT_FOUND;
    presetToC(brushes[index], *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_terrain_brush_stamp(const char* procedural_id, uint32_t size, uint64_t seed, float* out_alpha) {
    if (!procedural_id || !out_alpha) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Terrain::BrushStamp stamp;
    if (!Caffeine::Terrain::generateProceduralStamp(procedural_id, size, seed, stamp)) {
        return Caffeine::Terrain::findProceduralStamp(procedural_id) ? CAFFEINE_INVALID_ARGUMENT : CAFFEINE_NOT_FOUND;
    }
    std::memcpy(out_alpha, stamp.alpha.data(), stamp.alpha.size() * sizeof(float));
    return CAFFEINE_OK;
}

CaffeineResult caffeine_terrain_brush_parse(const char* text, CaffeineBrushPreset* out, char* error, size_t error_size) {
    if (error && error_size > 0) error[0] = '\0';
    if (!text || !out) return CAFFEINE_INVALID_ARGUMENT;
    Caffeine::Terrain::BrushPreset preset;
    std::string message;
    if (!Caffeine::Terrain::brushFromText(text, preset, &message)) {
        if (error && error_size > 0) std::snprintf(error, error_size, "%s", message.c_str());
        return CAFFEINE_INVALID_ARGUMENT;
    }
    presetToC(preset, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_terrain_brush_format(const CaffeineBrushPreset* preset, char* text, size_t text_size) {
    if (!preset || !text || text_size == 0) return CAFFEINE_INVALID_ARGUMENT;
    const std::string result = Caffeine::Terrain::brushToText(presetFromC(*preset));
    if (result.size() + 1 > text_size) return CAFFEINE_ERROR;
    std::memcpy(text, result.c_str(), result.size() + 1);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_stroke_begin_preset(CaffeineSession* session, CaffeineEntity entityId,
                                                            const CaffeineBrushPreset* preset) {
    using namespace Caffeine;
    if (!session || !preset) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(*session, entityId);
    auto* component = session->world.get<ECS::TerrainComponent>(entity);
    auto* heightmap = Terrain::TerrainCache::instance().heightmapFor(entity);
    if (!component || !heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;

    Terrain::BrushPreset settings = presetFromC(*preset);
    // A picture is a project asset: the asset manager says where it is.
    Assets::AssetManager& manager = session->assetManager;
    manager.setProjectRoot(session->context.projectRootPath);
    manager.setAssetRoot(session->assetRoot);
    manager.setEngineAssetRoot(Assets::MeshCache::engineAssetsRoot());
    std::string error;
    if (!Terrain::resolveBrushStamp(
            settings,
            [&](const std::string& path) {
                const Assets::AssetReference ref = manager.resolveReference(path);
                return ref.ok() ? ref.absolutePath : std::string();
            },
            &error)) {
        return CAFFEINE_ERROR;
    }

    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    session->terrainStroke.stroke = std::make_unique<Terrain::TerrainStroke>(*heightmap, *component, settings.brush);
    session->terrainStroke.stroke->setMasks(Terrain::TerrainCache::instance().masksFor(entity));
    session->terrainStroke.entity = entityId;
    session->terrainStroke.heightmap = heightmap;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_stroke_begin(CaffeineSession* session, CaffeineEntity entityId,
                                                     const CaffeineTerrainBrush* brush,
                                                     const float* stamp_alpha, uint32_t stamp_size) {
    using namespace Caffeine;
    if (!session || !brush) return CAFFEINE_INVALID_ARGUMENT;
    if (!entityAlive(*session, entityId)) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityOf(*session, entityId);
    auto* component = session->world.get<ECS::TerrainComponent>(entity);
    auto* heightmap = Terrain::TerrainCache::instance().heightmapFor(entity);
    if (!component || !heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    if (stamp_alpha && (stamp_size < 2 || stamp_size > 1024)) return CAFFEINE_INVALID_ARGUMENT;

    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);

    Terrain::StrokeBrush settings;
    settings.mode = static_cast<Terrain::TerrainBrushMode>(std::clamp(brush->mode, 0, 15));
    settings.radiusM = std::clamp(brush->radius_m, 0.05f, 2000.0f);
    settings.strength = std::max(brush->strength, 0.0f);
    settings.spacingM = std::max(brush->spacing_m, 0.0f);
    settings.falloff = static_cast<Terrain::FalloffCurve>(std::clamp(brush->falloff, 0, 3));
    settings.rotationDegrees = brush->rotation_degrees;
    settings.targetHeightM = brush->target_height_m;
    settings.pressureToStrength = std::clamp(brush->pressure_to_strength, 0.0f, 1.0f);
    settings.seed = brush->seed;
    if (stamp_alpha) {
        settings.stamp.size = stamp_size;
        settings.stamp.alpha.assign(stamp_alpha, stamp_alpha + static_cast<size_t>(stamp_size) * stamp_size);
    }
    session->terrainStroke.stroke = std::make_unique<Terrain::TerrainStroke>(*heightmap, *component, settings);
    session->terrainStroke.entity = entityId;
    session->terrainStroke.heightmap = heightmap;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_stroke_point(CaffeineSession* session, double x, double y, double z,
                                                     float pressure, uint32_t* out_stamps) {
    using namespace Caffeine;
    if (out_stamps) *out_stamps = 0;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    auto& slot = session->terrainStroke;
    if (!slot.stroke && !slot.paint && !slot.veg && !slot.mask) return CAFFEINE_NOT_FOUND;
    const ECS::Entity entity = entityAlive(*session, slot.entity) ? entityOf(*session, slot.entity) : ECS::Entity::INVALID;
    auto* component = entity.isValid() ? session->world.get<ECS::TerrainComponent>(entity) : nullptr;
    if (slot.mask) {
        auto* masks = component ? Terrain::TerrainCache::instance().masksFor(entity) : nullptr;
        if (!masks || !masks->findStored(slot.mask->mask())) {
            slot.mask.reset();
            return CAFFEINE_NOT_FOUND;
        }
        const Mat4 maskWorld = Scene::computeWorldMatrix(session->world, entity);
        const Vec3 maskLocal = maskWorld.inverted().transformPoint(Vec3(static_cast<f32>(x), static_cast<f32>(y), static_cast<f32>(z)));
        const uint32_t laidMask = slot.mask->addPoint(Terrain::StrokePoint{maskLocal.x, maskLocal.z, std::clamp(pressure, 0.0f, 1.0f)});
        if (out_stamps) *out_stamps = laidMask;
        if (slot.mask->dirty().valid) {
            const auto* stored = masks->findStored(slot.mask->mask());
            Terrain::TerrainCache::instance().commitMaskEdit(entity, *component, slot.mask->dirty(), stored->resolutionX, stored->resolutionZ);
            slot.mask->clearDirty();
        }
        return CAFFEINE_OK;
    }
    if (slot.veg) {
        if (!component || !Terrain::TerrainCache::instance().vegetationFor(entity)) {
            slot.veg.reset();
            return CAFFEINE_NOT_FOUND;
        }
        const Mat4 vegWorld = Scene::computeWorldMatrix(session->world, entity);
        const Vec3 vegLocal = vegWorld.inverted().transformPoint(Vec3(static_cast<f32>(x), static_cast<f32>(y), static_cast<f32>(z)));
        const uint32_t laidVeg = slot.veg->addPoint(Terrain::StrokePoint{vegLocal.x, vegLocal.z, std::clamp(pressure, 0.0f, 1.0f)});
        if (out_stamps) *out_stamps = laidVeg;
        // The chunks under the brush are drawn again now, so the stroke shows as it goes.
        Terrain::VegetationRecord live;
        live.hasChunks = true;
        const float reach = slot.vegRadius + 8.0f;
        live.minChunkX = Terrain::TerrainVegetation::chunkOf(vegLocal.x - reach);
        live.maxChunkX = Terrain::TerrainVegetation::chunkOf(vegLocal.x + reach);
        live.minChunkZ = Terrain::TerrainVegetation::chunkOf(vegLocal.z - reach);
        live.maxChunkZ = Terrain::TerrainVegetation::chunkOf(vegLocal.z + reach);
        if (laidVeg > 0) Terrain::TerrainCache::instance().commitVegetationEdit(entity, *component, live);
        return CAFFEINE_OK;
    }
    if (slot.paint) {
        // A paint stroke: the same world-to-terrain mapping, onto the layer map.
        if (!component || Terrain::TerrainCache::instance().layerMapFor(entity) != slot.layers) {
            slot.paint.reset();
            slot.layers = nullptr;
            return CAFFEINE_NOT_FOUND;
        }
        const Mat4 paintWorld = Scene::computeWorldMatrix(session->world, entity);
        const Vec3 paintLocal = paintWorld.inverted().transformPoint(Vec3(static_cast<f32>(x), static_cast<f32>(y), static_cast<f32>(z)));
        const uint32_t laidPaint = slot.paint->addPoint(Terrain::StrokePoint{paintLocal.x, paintLocal.z, std::clamp(pressure, 0.0f, 1.0f)});
        if (out_stamps) *out_stamps = laidPaint;
        if (slot.paint->dirty().valid) {
            Terrain::TerrainCache::instance().commitLayerEdit(entity, *component, slot.paint->dirty());
            slot.paint->clearDirty();
        }
        return CAFFEINE_OK;
    }
    // The terrain this stroke edits is gone, or was replaced under it: drop the stroke instead of writing into freed memory.
    if (!component || Terrain::TerrainCache::instance().heightmapFor(entity) != slot.heightmap) {
        slot.stroke.reset();
        slot.heightmap = nullptr;
        return CAFFEINE_NOT_FOUND;
    }
    const Mat4 world = Scene::computeWorldMatrix(session->world, entity);
    const Vec3 local = world.inverted().transformPoint(Vec3(static_cast<f32>(x), static_cast<f32>(y), static_cast<f32>(z)));
    const uint32_t laid = slot.stroke->addPoint(Terrain::StrokePoint{local.x, local.z, std::clamp(pressure, 0.0f, 1.0f)});
    if (out_stamps) *out_stamps = laid;
    if (slot.stroke->dirty().any()) {
        Terrain::TerrainCache::instance().commitHeightEdit(entity, *component, slot.stroke->dirty().changed(), false);
        slot.stroke->clearDirty();
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_stroke_end(CaffeineSession* session, CaffeineTerrainStrokeResult* out) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    return endTerrainStroke(*session, out);
}

CaffeineResult caffeine_session_terrain_stroke_revert(CaffeineSession* session, uint32_t record) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    return applyTerrainRecord(*session, record, true);
}

CaffeineResult caffeine_session_terrain_stroke_reapply(CaffeineSession* session, uint32_t record) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    return applyTerrainRecord(*session, record, false);
}

// ----------------------------------------------------------------------------------------------- terrain layers (v29)

namespace {

/// The terrain component of an entity, or null; the entity of `entityId` is set when it is alive.
Caffeine::ECS::TerrainComponent* terrainOf(CaffeineSession& session, CaffeineEntity entityId, Caffeine::ECS::Entity& entity) {
    entity = Caffeine::ECS::Entity::INVALID;
    if (!entityAlive(session, entityId)) return nullptr;
    entity = entityOf(session, entityId);
    return session.world.get<Caffeine::ECS::TerrainComponent>(entity);
}

void paletteLayerToC(const Caffeine::Terrain::PaletteLayer& layer, uint32_t texels, CaffeinePaletteLayer& out) {
    out = CaffeinePaletteLayer{};
    copyText(out.name, sizeof(out.name), layer.name.c_str());
    copyText(out.albedo, sizeof(out.albedo), layer.albedo.c_str());
    copyText(out.normal, sizeof(out.normal), layer.normal.c_str());
    out.tile_size_m = layer.tileSizeM;
    out.rotation_degrees = layer.rotationDegrees;
    for (int i = 0; i < 3; ++i) out.tint[i] = layer.tint[i];
    out.resolution = layer.resolution;
    out.locked = layer.locked ? 1 : 0;
    out.texels = texels;
}

/// A painted layer's lock is a property of the palette; the map reads it before every edit.
void syncLayerLocks(const Caffeine::Terrain::TerrainPalette& palette, Caffeine::Terrain::TerrainLayerMap& map) {
    for (uint32_t layer = 0; layer < Caffeine::Terrain::TerrainLayerMap::kMaxLayers; ++layer) {
        const Caffeine::Terrain::PaletteLayer* entry = palette.find(layer);
        map.setLocked(layer, entry && entry->locked);
    }
}

void copyReason(char* destination, size_t size, const std::string& text) {
    if (destination && size > 0) copyText(destination, size, text.c_str());
}

/// A terrain that is ready to paint: layers on, a map and a palette.
struct PaintTarget {
    Caffeine::ECS::Entity entity = Caffeine::ECS::Entity::INVALID;
    Caffeine::ECS::TerrainComponent* component = nullptr;
    Caffeine::Terrain::TerrainLayerMap* map = nullptr;
    Caffeine::Terrain::TerrainPalette* palette = nullptr;
};

CaffeineResult paintTarget(CaffeineSession& session, CaffeineEntity entityId, PaintTarget& out) {
    using namespace Caffeine;
    out = PaintTarget{};
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(session, entityId, entity);
    if (!component) return entityAlive(session, entityId) ? CAFFEINE_NOT_FOUND : CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session.world, entity);
    if (!component->useLayers) return CAFFEINE_ERROR;
    out.map = cache.layerMapFor(entity);
    out.palette = cache.paletteFor(entity);
    if (!out.map || out.map->empty() || !out.palette) return CAFFEINE_ERROR;
    out.entity = entity;
    out.component = component;
    return CAFFEINE_OK;
}

}  // namespace

CaffeineResult caffeine_session_terrain_layers_enable(CaffeineSession* session, CaffeineEntity entityId, int enabled) {
    using namespace Caffeine;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(*session, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session->world, entity);
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    if (enabled) {
        if (!cache.enableLayers(entity, *component)) return CAFFEINE_ERROR;
    } else {
        cache.disableLayers(entity, *component);
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_layers(const CaffeineSession* session, CaffeineEntity entityId, CaffeineTerrainLayers* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    *out = CaffeineTerrainLayers{};
    out->enabled = component->useLayers ? 1 : 0;
    auto& cache = Terrain::TerrainCache::instance();
    if (const auto* palette = cache.paletteFor(entity)) out->palette_count = static_cast<uint32_t>(palette->size());
    if (const auto* map = cache.layerMapFor(entity)) {
        out->map_x = map->resolutionX();
        out->map_z = map->resolutionZ();
    }
#ifdef CF_HAS_SDL3
    if (const Terrain::TerrainGpuTextures* gpu = cache.gpuTexturesFor(entity)) {
        out->gpu_slices = static_cast<uint32_t>(gpu->slotLayers.size());
        out->gpu_array_size = gpu->arraySize;
        out->gpu_array_bytes = gpu->arrayBytes;
    }
#endif
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_palette_layer(const CaffeineSession* session, CaffeineEntity entityId, uint32_t index,
                                                      CaffeinePaletteLayer* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    const auto* palette = cache.paletteFor(entity);
    const Terrain::PaletteLayer* layer = palette ? palette->find(index) : nullptr;
    if (!layer) return CAFFEINE_NOT_FOUND;
    // How many texels use each layer: counted once per layer revision, not once per layer asked for.
    if (const auto* map = cache.layerMapFor(entity); map && !map->empty()) {
        if (mutableSession.layerUsageEntity != entityId || mutableSession.layerUsageRevision != component->layerRevision ||
            mutableSession.layerUsage.size() != palette->size()) {
            mutableSession.layerUsage = map->usage(static_cast<uint32_t>(palette->size()));
            mutableSession.layerUsageEntity = entityId;
            mutableSession.layerUsageRevision = component->layerRevision;
        }
    } else {
        mutableSession.layerUsage.assign(palette->size(), 0);
    }
    paletteLayerToC(*layer, index < mutableSession.layerUsage.size() ? mutableSession.layerUsage[index] : 0, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_palette_orm(const CaffeineSession* session, CaffeineEntity entityId, uint32_t index, char* out,
                                                    size_t capacity) {
    using namespace Caffeine;
    if (!session || !out || capacity == 0) return CAFFEINE_INVALID_ARGUMENT;
    ECS::Entity entity;
    if (!terrainOf(const_cast<CaffeineSession&>(*session), entityId, entity)) return CAFFEINE_NOT_FOUND;
    const auto* palette = Terrain::TerrainCache::instance().paletteFor(entity);
    const Terrain::PaletteLayer* layer = palette ? palette->find(index) : nullptr;
    if (!layer) return CAFFEINE_NOT_FOUND;
    copyText(out, capacity, layer->orm.c_str());
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_palette_depth(const CaffeineSession* session, CaffeineEntity entityId, uint32_t index,
                                                      float* out_metres) {
    using namespace Caffeine;
    if (!session || !out_metres) return CAFFEINE_INVALID_ARGUMENT;
    ECS::Entity entity;
    if (!terrainOf(const_cast<CaffeineSession&>(*session), entityId, entity)) return CAFFEINE_NOT_FOUND;
    const auto* palette = Terrain::TerrainCache::instance().paletteFor(entity);
    const Terrain::PaletteLayer* layer = palette ? palette->find(index) : nullptr;
    if (!layer) return CAFFEINE_NOT_FOUND;
    *out_metres = layer->depthM;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_palette_text(const CaffeineSession* session, CaffeineEntity entityId, char* out,
                                                     size_t capacity, size_t* needed) {
    using namespace Caffeine;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    if (!terrainOf(mutableSession, entityId, entity)) return CAFFEINE_NOT_FOUND;
    const auto* palette = Terrain::TerrainCache::instance().paletteFor(entity);
    if (!palette) return CAFFEINE_NOT_FOUND;
    const std::string text = palette->toText();
    if (needed) *needed = text.size() + 1;
    if (out && capacity > 0) {
        copyText(out, capacity, text.c_str());
        if (text.size() + 1 > capacity) return CAFFEINE_ERROR;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_palette_apply(CaffeineSession* session, CaffeineEntity entityId, const char* text,
                                                      uint32_t merge_into, uint32_t* out_record, char* error, size_t error_size) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session || !text) return CAFFEINE_INVALID_ARGUMENT;
    PaintTarget target;
    if (const CaffeineResult found = paintTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    Terrain::TerrainPalette parsed;
    std::string reason;
    if (!Terrain::TerrainPalette::fromText(text, parsed, &reason)) {
        copyReason(error, error_size, reason);
        return CAFFEINE_ERROR;
    }
    if (parsed.size() < target.palette->size()) {
        copyReason(error, error_size, "the text has fewer layers than the palette: remove a layer with its own call, which renumbers the painting");
        return CAFFEINE_ERROR;
    }
    if (parsed == *target.palette) return CAFFEINE_OK;
    if (merge_into != 0) {
        auto found = session->terrainRecords.find(merge_into);
        if (found != session->terrainRecords.end() && found->second.entity == entityId &&
            found->second.kind == CaffeineSession::TerrainStrokeRecord::Kind::Palette && found->second.layerRecord.empty()) {
            // The same edit continuing (a slider being dragged): the record keeps its first `before`, takes the new `after`.
            session->terrainRecordBytes -= std::min(session->terrainRecordBytes, found->second.bytes());
            found->second.paletteAfter = parsed.toText();
            session->terrainRecordBytes += found->second.bytes();
            *target.palette = std::move(parsed);
            Terrain::TerrainCache::instance().commitLayerEdit(target.entity, *target.component);
            session->context.markDirty();
            if (out_record) *out_record = merge_into;
            return CAFFEINE_OK;
        }
    }
    CaffeineSession::TerrainStrokeRecord record;
    record.entity = entityId;
    record.kind = CaffeineSession::TerrainStrokeRecord::Kind::Palette;
    record.paletteBefore = target.palette->toText();
    record.paletteAfter = parsed.toText();
    *target.palette = std::move(parsed);
    Terrain::TerrainCache::instance().commitLayerEdit(target.entity, *target.component);
    session->context.markDirty();
    const uint32_t id = keepTerrainRecord(*session, std::move(record));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

namespace {

/// Runs a palette edit that renumbers layers: `edit` changes the palette and the map; the record keeps both sides.
template <typename Edit>
CaffeineResult renumberingEdit(CaffeineSession& session, CaffeineEntity entityId, uint32_t* out_record, Edit&& edit) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    PaintTarget target;
    if (const CaffeineResult found = paintTarget(session, entityId, target); found != CAFFEINE_OK) return found;
    if (session.terrainStroke.stroke || session.terrainStroke.paint || session.terrainStroke.veg || session.terrainStroke.mask) endTerrainStroke(session, nullptr);
    CaffeineSession::TerrainStrokeRecord record;
    record.entity = entityId;
    record.kind = CaffeineSession::TerrainStrokeRecord::Kind::Palette;
    record.paletteBefore = target.palette->toText();
    const Terrain::TerrainLayerMap before = *target.map;  // a copy: the diff is what undo keeps
    if (!edit(*target.palette, *target.map)) return CAFFEINE_INVALID_ARGUMENT;
    record.paletteAfter = target.palette->toText();
    record.layerRecord = Terrain::diffLayerMaps(before, *target.map);
    Terrain::TerrainCache::instance().commitLayerEdit(target.entity, *target.component);
    session.context.markDirty();
    const uint32_t id = keepTerrainRecord(session, std::move(record));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

}  // namespace

CaffeineResult caffeine_session_terrain_palette_remove(CaffeineSession* session, CaffeineEntity entityId, uint32_t index,
                                                       uint32_t* out_record) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    return renumberingEdit(*session, entityId, out_record, [&](Caffeine::Terrain::TerrainPalette& palette, Caffeine::Terrain::TerrainLayerMap& map) {
        // The last layer cannot go: a terrain is always painted with something.
        if (index >= palette.size() || palette.size() <= 1) return false;
        map.removeLayer(index);
        palette.remove(index);
        return true;
    });
}

CaffeineResult caffeine_session_terrain_palette_move(CaffeineSession* session, CaffeineEntity entityId, uint32_t from, uint32_t to,
                                                     uint32_t* out_record) {
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    return renumberingEdit(*session, entityId, out_record, [&](Caffeine::Terrain::TerrainPalette& palette, Caffeine::Terrain::TerrainLayerMap& map) {
        if (from >= palette.size() || to >= palette.size() || from == to) return false;
        map.moveLayer(from, to);
        palette.move(from, to);
        return true;
    });
}

CaffeineResult caffeine_session_terrain_paint_begin(CaffeineSession* session, CaffeineEntity entityId, const CaffeinePaintBrush* brush) {
    using namespace Caffeine;
    if (!session || !brush) return CAFFEINE_INVALID_ARGUMENT;
    PaintTarget target;
    if (const CaffeineResult found = paintTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    auto* heightmap = Terrain::TerrainCache::instance().heightmapFor(target.entity);
    if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    if (brush->mode < CAFFEINE_PAINT_PAINT || brush->mode > CAFFEINE_PAINT_SMOOTH) return CAFFEINE_INVALID_ARGUMENT;
    if (brush->layer >= target.palette->size() || brush->from_layer >= target.palette->size()) return CAFFEINE_INVALID_ARGUMENT;

    Terrain::BrushPreset settings = presetFromC(brush->shape);
    Assets::AssetManager& manager = session->assetManager;
    manager.setProjectRoot(session->context.projectRootPath);
    manager.setAssetRoot(session->assetRoot);
    manager.setEngineAssetRoot(Assets::MeshCache::engineAssetsRoot());
    std::string error;
    if (!Terrain::resolveBrushStamp(
            settings,
            [&](const std::string& path) {
                const Assets::AssetReference ref = manager.resolveReference(path);
                return ref.ok() ? ref.absolutePath : std::string();
            },
            &error)) {
        return CAFFEINE_ERROR;
    }
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    syncLayerLocks(*target.palette, *target.map);
    Terrain::PaintBrush paint;
    paint.shape = settings.brush;
    paint.mode = static_cast<Terrain::PaintMode>(brush->mode);
    paint.layer = brush->layer;
    paint.fromLayer = brush->from_layer;
    session->terrainStroke.paint = std::make_unique<Terrain::TerrainPaintStroke>(*target.map, *heightmap, *target.component, paint);
    session->terrainStroke.paint->setMasks(Terrain::TerrainCache::instance().masksFor(target.entity));
    session->terrainStroke.entity = entityId;
    session->terrainStroke.heightmap = heightmap;
    session->terrainStroke.layers = target.map;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask_paint_begin(CaffeineSession* session, CaffeineEntity entityId, const CaffeineMaskBrush* brush) {
    using namespace Caffeine;
    if (!session || !brush) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (const CaffeineResult found = terrainMaskView(session, entityId, view); found != CAFFEINE_OK) return found;
    if (brush->mode < CAFFEINE_MASK_PAINT || brush->mode > CAFFEINE_MASK_SMOOTH) return CAFFEINE_INVALID_ARGUMENT;
    const std::string name(brush->mask, strnlen(brush->mask, sizeof(brush->mask)));
    if (Terrain::TerrainMasks::isBuiltin(name)) return CAFFEINE_INVALID_ARGUMENT;  // derived from the ground, not painted
    if (!view.masks->findStored(name)) return CAFFEINE_NOT_FOUND;

    Terrain::BrushPreset settings = presetFromC(brush->shape);
    Assets::AssetManager& manager = session->assetManager;
    manager.setProjectRoot(session->context.projectRootPath);
    manager.setAssetRoot(session->assetRoot);
    manager.setEngineAssetRoot(Assets::MeshCache::engineAssetsRoot());
    std::string error;
    if (!Terrain::resolveBrushStamp(
            settings,
            [&](const std::string& path) {
                const Assets::AssetReference ref = manager.resolveReference(path);
                return ref.ok() ? ref.absolutePath : std::string();
            },
            &error)) {
        return CAFFEINE_ERROR;
    }
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    Terrain::MaskPaintBrush paint;
    paint.shape = settings.brush;
    paint.mode = static_cast<Terrain::MaskPaintMode>(brush->mode);
    paint.value = brush->value;
    session->terrainStroke.mask = std::make_unique<Terrain::TerrainMaskStroke>(*view.masks, name, *view.map, *view.component, paint);
    session->terrainStroke.entity = entityId;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask_create(CaffeineSession* session, CaffeineEntity entityId, const char* name, uint32_t resolution_x,
                                                    uint32_t resolution_z, float value, const char* from, uint32_t* out_record,
                                                    char* error, size_t error_size) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session || !name) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (const CaffeineResult found = terrainMaskView(session, entityId, view); found != CAFFEINE_OK) return found;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    if (resolution_x == 0) resolution_x = view.component->resolutionX;
    if (resolution_z == 0) resolution_z = view.component->resolutionZ;
    CaffeineSession::TerrainStrokeRecord kept;
    kept.entity = entityId;
    kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Mask;
    std::string reason;
    if (!Terrain::createMask(*view.masks, view.frame, name, resolution_x, resolution_z, std::clamp(value, 0.0f, 1.0f), from ? from : "",
                             kept.maskRecord, &reason)) {
        copyReason(error, error_size, reason);
        return CAFFEINE_INVALID_ARGUMENT;
    }
    const Terrain::LayerBounds all;
    Terrain::TerrainCache::instance().commitMaskEdit(entityOf(*session, entityId), *const_cast<ECS::TerrainComponent*>(view.component), all);
    session->context.markDirty();
    const uint32_t id = keepTerrainRecord(*session, std::move(kept));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_mask_edit(CaffeineSession* session, CaffeineEntity entityId, const char* name, int32_t op, float value,
                                                  uint32_t* out_record) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session || !name || op < CAFFEINE_MASK_OP_FILL || op > CAFFEINE_MASK_OP_DELETE) return CAFFEINE_INVALID_ARGUMENT;
    TerrainMaskView view;
    if (const CaffeineResult found = terrainMaskView(session, entityId, view); found != CAFFEINE_OK) return found;
    const std::string key(name);
    if (Terrain::TerrainMasks::isBuiltin(key)) return CAFFEINE_INVALID_ARGUMENT;
    if (!view.masks->findStored(key)) return CAFFEINE_NOT_FOUND;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    CaffeineSession::TerrainStrokeRecord kept;
    kept.entity = entityId;
    kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Mask;
    if (!Terrain::editMask(*view.masks, key, static_cast<Terrain::MaskOp>(op), std::clamp(value, 0.0f, 1.0f), kept.maskRecord, nullptr)) {
        return CAFFEINE_ERROR;
    }
    if (kept.maskRecord.empty()) return CAFFEINE_OK;  // nothing changed: no undo step
    Terrain::TerrainCache::instance().commitMaskEdit(entityOf(*session, entityId), *const_cast<ECS::TerrainComponent*>(view.component));
    session->context.markDirty();
    const uint32_t id = keepTerrainRecord(*session, std::move(kept));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

namespace {

Caffeine::Terrain::SplineDesc splineFromC(const CaffeineSplineDesc& in, const CaffeineSplinePoint* points, uint32_t count,
                                          const Caffeine::Mat4& inverseWorld, float halfX, float halfZ) {
    using namespace Caffeine;
    Terrain::SplineDesc desc;
    desc.kind = in.kind == CAFFEINE_SPLINE_RIVER ? Terrain::SplineKind::River : Terrain::SplineKind::Road;
    desc.widthM = in.width_m;
    desc.shoulderM = in.shoulder_m;
    desc.depthM = in.depth_m;
    desc.smoothM = in.smooth_m;
    desc.maxGrade = in.max_grade;
    desc.layer = in.layer;
    desc.layerStrength = in.layer_strength;
    desc.mask.assign(in.mask, strnlen(in.mask, sizeof(in.mask)));
    for (uint32_t i = 0; i < count; ++i) {
        // World space to the terrain's own space (metres from its centre), then to metres from its corner.
        const Vec3 local = inverseWorld.transformPoint(Vec3(static_cast<f32>(points[i].x), static_cast<f32>(points[i].y), static_cast<f32>(points[i].z)));
        desc.points.push_back({local.x + halfX, local.z + halfZ, points[i].width_m});
    }
    return desc;
}

}  // namespace

CaffeineResult caffeine_session_terrain_spline_apply(CaffeineSession* session, CaffeineEntity entityId, const CaffeineSplineDesc* desc,
                                                     const CaffeineSplinePoint* points, uint32_t point_count, uint32_t* out_record,
                                                     float* out_length_m, char* error, size_t error_size) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (out_length_m) *out_length_m = 0.0f;
    if (!session || !desc || !points || point_count == 0 || point_count > Terrain::kMaxSplinePoints) return CAFFEINE_INVALID_ARGUMENT;
    if (desc->kind < CAFFEINE_SPLINE_ROAD || desc->kind > CAFFEINE_SPLINE_RIVER) return CAFFEINE_INVALID_ARGUMENT;
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(*session, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session->world, entity);
    auto* heightmap = cache.heightmapFor(entity);
    if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);

    Terrain::TerrainLayerMap* layerMap = nullptr;
    if (desc->layer >= 0) {
        layerMap = component->useLayers ? cache.layerMapFor(entity) : nullptr;
        if (Terrain::TerrainPalette* palette = cache.paletteFor(entity); palette && layerMap) {
            syncLayerLocks(*palette, *layerMap);
            if (static_cast<size_t>(desc->layer) >= palette->size()) {
                copyReason(error, error_size, "that palette layer does not exist");
                return CAFFEINE_INVALID_ARGUMENT;
            }
        }
    }
    const Mat4 world = Scene::computeWorldMatrix(session->world, entity);
    const Terrain::SplineDesc spline = splineFromC(*desc, points, point_count, world.inverted(), component->worldSizeX * 0.5f, component->worldSizeZ * 0.5f);
    CaffeineSession::TerrainStrokeRecord kept;
    kept.entity = entityId;
    kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Spline;
    std::string reason;
    if (!Terrain::applySpline(*heightmap, layerMap, cache.masksFor(entity), *component, spline, kept.splineRecord, &reason)) {
        copyReason(error, error_size, reason);
        return CAFFEINE_INVALID_ARGUMENT;
    }
    if (out_length_m) *out_length_m = kept.splineRecord.lengthM;
    if (kept.splineRecord.empty()) return CAFFEINE_OK;  // nothing changed: no undo step
    if (kept.splineRecord.height.region.valid) cache.commitHeightEdit(entity, *component, kept.splineRecord.height.region, true);
    if (kept.splineRecord.layers.region.valid) cache.commitLayerEdit(entity, *component, kept.splineRecord.layers.region);
    if (!kept.splineRecord.mask.empty()) {
        const auto* stored = cache.masksFor(entity)->findStored(kept.splineRecord.mask.mask);
        cache.commitMaskEdit(entity, *component, kept.splineRecord.mask.whole ? Terrain::LayerBounds{} : kept.splineRecord.mask.region,
                             stored ? stored->resolutionX : 0, stored ? stored->resolutionZ : 0);
    }
    session->context.markDirty();
    const uint32_t id = keepTerrainRecord(*session, std::move(kept));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_spline_sample(const CaffeineSession* session, CaffeineEntity entityId, const CaffeineSplineDesc* desc,
                                                      const CaffeineSplinePoint* points, uint32_t point_count, float step_m,
                                                      CaffeineSplineSample* out, uint32_t capacity, uint32_t* out_count) {
    using namespace Caffeine;
    if (out_count) *out_count = 0;
    if (!session || !desc || !points || !out_count || point_count == 0 || point_count > Terrain::kMaxSplinePoints || !(step_m > 0.0f)) {
        return CAFFEINE_INVALID_ARGUMENT;
    }
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    TerrainMaskView view;
    if (const CaffeineResult found = terrainMaskView(session, entityId, view); found != CAFFEINE_OK) return found;
    const ECS::Entity entity = entityOf(mutableSession, entityId);
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entity);
    const Terrain::SplineDesc spline = splineFromC(*desc, points, point_count, world.inverted(), view.component->worldSizeX * 0.5f, view.component->worldSizeZ * 0.5f);
    std::string reason;
    if (!Terrain::validateSpline(spline, view.frame, &reason)) return CAFFEINE_INVALID_ARGUMENT;
    const std::vector<Terrain::SplineSample> samples = Terrain::sampleSpline(spline, view.frame, step_m);
    *out_count = static_cast<uint32_t>(samples.size());
    for (size_t i = 0; out && i < samples.size() && i < capacity; ++i) {
        const Vec3 at = world.transformPoint(Vec3(samples[i].x - view.component->worldSizeX * 0.5f, samples[i].height, samples[i].z - view.component->worldSizeZ * 0.5f));
        out[i] = CaffeineSplineSample{at.x, at.y, at.z, samples[i].width, samples[i].along};
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_autolayer(CaffeineSession* session, CaffeineEntity entityId, const char* rules, uint32_t fallback,
                                                  const uint32_t* region, uint32_t* out_record, char* error, size_t error_size) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session || !rules) return CAFFEINE_INVALID_ARGUMENT;
    PaintTarget target;
    if (const CaffeineResult found = paintTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    auto& cache = Terrain::TerrainCache::instance();
    auto* heightmap = cache.heightmapFor(target.entity);
    if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    Terrain::BiomeTable table;
    std::string reason;
    if (!Terrain::BiomeTable::fromText(rules, table, &reason)) {
        copyReason(error, error_size, reason);
        return CAFFEINE_ERROR;
    }
    if (fallback >= target.palette->size()) {
        copyReason(error, error_size, "the fallback layer is not in the palette");
        return CAFFEINE_INVALID_ARGUMENT;
    }
    for (const Terrain::BiomeRule& rule : table.rules()) {
        if (rule.classId >= target.palette->size()) {
            copyReason(error, error_size, "class " + std::to_string(rule.classId) + " is not a layer of the palette");
            return CAFFEINE_INVALID_ARGUMENT;
        }
    }
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    syncLayerLocks(*target.palette, *target.map);
    Terrain::AutoLayerOptions options;
    options.fallbackLayer = fallback;
    if (region) options.region = Terrain::LayerBounds{region[0], region[1], region[2], region[3], true};
    CaffeineSession::TerrainStrokeRecord record;
    record.entity = entityId;
    record.kind = CaffeineSession::TerrainStrokeRecord::Kind::Layers;
    record.layerRecord = Terrain::autoLayer(*target.map, *heightmap, *target.component, cache.masksFor(target.entity), table, options);
    if (record.layerRecord.empty()) return CAFFEINE_OK;
    cache.commitLayerEdit(target.entity, *target.component, record.layerRecord.region);
    session->context.markDirty();
    const uint32_t id = keepTerrainRecord(*session, std::move(record));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_layer_at(const CaffeineSession* session, CaffeineEntity entityId, double x, double y, double z,
                                                 CaffeineLayerSample* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component || !component->useLayers) return CAFFEINE_NOT_FOUND;
    const Terrain::TerrainLayerMap* map = Terrain::TerrainCache::instance().layerMapFor(entity);
    if (!map || map->empty()) return CAFFEINE_NOT_FOUND;
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entity);
    const Vec3 local = world.inverted().transformPoint(Vec3(static_cast<f32>(x), static_cast<f32>(y), static_cast<f32>(z)));
    const double u = (static_cast<double>(local.x) + component->worldSizeX * 0.5) / component->worldSizeX;
    const double v = (static_cast<double>(local.z) + component->worldSizeZ * 0.5) / component->worldSizeZ;
    if (u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0) return CAFFEINE_NOT_FOUND;
    const uint32_t tx = static_cast<uint32_t>(std::lround(u * (map->resolutionX() - 1)));
    const uint32_t tz = static_cast<uint32_t>(std::lround(v * (map->resolutionZ() - 1)));
    const Terrain::LayerTexel& texel = map->at(tx, tz);
    *out = CaffeineLayerSample{};
    for (int slot = 0; slot < 4; ++slot) {
        out->layer[slot] = texel.index[slot];
        out->weight[slot] = static_cast<float>(texel.weight[slot]) / 255.0f;
    }
    return CAFFEINE_OK;
}

// ------------------------------------------------------------------------------------------ terrain vegetation (v30)

namespace {

struct VegTarget {
    Caffeine::ECS::Entity entity = Caffeine::ECS::Entity::INVALID;
    Caffeine::ECS::TerrainComponent* component = nullptr;
    Caffeine::Terrain::TerrainVegetation* veg = nullptr;
};

CaffeineResult vegTarget(CaffeineSession& session, CaffeineEntity entityId, VegTarget& out) {
    using namespace Caffeine;
    out = VegTarget{};
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(session, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session.world, entity);
    if (!component->useVegetation) return CAFFEINE_ERROR;
    out.veg = cache.vegetationFor(entity);
    if (!out.veg) return CAFFEINE_ERROR;
    out.entity = entity;
    out.component = component;
    return CAFFEINE_OK;
}

void vegSpeciesToC(const Caffeine::Terrain::VegetationSpecies& s, uint32_t manual, CaffeineVegSpecies& out) {
    out = CaffeineVegSpecies{};
    out.uid = s.uid;
    copyText(out.name, sizeof(out.name), s.name.c_str());
    out.mesh_count = static_cast<uint32_t>(std::min<size_t>(s.meshes.size(), CAFFEINE_VEG_VARIANTS_MAX));
    for (uint32_t i = 0; i < out.mesh_count; ++i) copyText(out.meshes[i], sizeof(out.meshes[i]), s.meshes[i].c_str());
    copyText(out.material, sizeof(out.material), s.material.c_str());
    copyText(out.recipe, sizeof(out.recipe), s.recipe.c_str());
    out.recipe_hash = s.recipeHash;
    out.slot_material_count = static_cast<uint32_t>(std::min<size_t>(s.slotMaterials.size(), CAFFEINE_VEG_VARIANTS_MAX));
    for (uint32_t i = 0; i < out.slot_material_count; ++i) copyText(out.slot_materials[i], sizeof(out.slot_materials[i]), s.slotMaterials[i].c_str());
    out.adapt_count = static_cast<uint32_t>(std::min<size_t>(s.adapt.size(), CAFFEINE_VEG_ADAPT_MAX));
    for (uint32_t i = 0; i < out.adapt_count; ++i) {
        copyText(out.adapt[i].mask, sizeof(out.adapt[i].mask), s.adapt[i].mask.c_str());
        out.adapt[i].target = s.adapt[i].target;
        for (int c = 0; c < 3; ++c) {
            out.adapt[i].at0[c] = s.adapt[i].at0[c];
            out.adapt[i].at1[c] = s.adapt[i].at1[c];
        }
    }
    out.density_per_ha = s.densityPerHa;
    out.radius_m = s.radius;
    out.priority = s.priority;
    out.min_scale = s.minScale;
    out.max_scale = s.maxScale;
    out.tilt = s.tilt;
    out.sink_m = s.sinkM;
    out.tint_jitter = s.tintJitter;
    for (int i = 0; i < 3; ++i) out.tint[i] = s.tint[i];
    out.max_distance_m = s.maxDistance;
    out.procedural = !s.procedural ? 0 : s.painted ? 2 : 1;
    out.visible = s.visible ? 1 : 0;
    out.rule_count = static_cast<uint32_t>(std::min<size_t>(s.rules.size(), CAFFEINE_VEG_RULES_MAX));
    for (uint32_t i = 0; i < out.rule_count; ++i) {
        copyText(out.rules[i].mask, sizeof(out.rules[i].mask), s.rules[i].mask.c_str());
        out.rules[i].rise0 = s.rules[i].rise0;
        out.rules[i].rise1 = s.rules[i].rise1;
        out.rules[i].fall1 = s.rules[i].fall1;
        out.rules[i].fall0 = s.rules[i].fall0;
    }
    out.manual_instances = manual;
}

/// A species from its C struct. `existing` (the species with this uid now, or null) keeps the variants and rules past
/// the struct's capacity, so an edit through the struct never drops what it cannot show.
Caffeine::Terrain::VegetationSpecies vegSpeciesFromC(const CaffeineVegSpecies& in, const Caffeine::Terrain::VegetationSpecies* existing) {
    Caffeine::Terrain::VegetationSpecies s;
    s.uid = in.uid;
    s.name = in.name;
    for (uint32_t i = 0; i < std::min<uint32_t>(in.mesh_count, CAFFEINE_VEG_VARIANTS_MAX); ++i) s.meshes.push_back(in.meshes[i]);
    if (existing && existing->meshes.size() > CAFFEINE_VEG_VARIANTS_MAX && in.mesh_count >= CAFFEINE_VEG_VARIANTS_MAX) {
        s.meshes.insert(s.meshes.end(), existing->meshes.begin() + CAFFEINE_VEG_VARIANTS_MAX, existing->meshes.end());
    }
    s.material = in.material;
    for (uint32_t i = 0; i < std::min<uint32_t>(in.slot_material_count, CAFFEINE_VEG_VARIANTS_MAX); ++i) s.slotMaterials.push_back(in.slot_materials[i]);
    if (existing && existing->slotMaterials.size() > CAFFEINE_VEG_VARIANTS_MAX && in.slot_material_count >= CAFFEINE_VEG_VARIANTS_MAX) {
        s.slotMaterials.insert(s.slotMaterials.end(), existing->slotMaterials.begin() + CAFFEINE_VEG_VARIANTS_MAX, existing->slotMaterials.end());
    }
    s.recipe = in.recipe;
    s.recipeHash = in.recipe_hash;
    for (uint32_t i = 0; i < std::min<uint32_t>(in.adapt_count, CAFFEINE_VEG_ADAPT_MAX); ++i) {
        Caffeine::Terrain::VegetationAdapt a;
        a.mask = in.adapt[i].mask;
        a.target = static_cast<Caffeine::u8>(in.adapt[i].target != 0 ? 1 : 0);
        for (int c = 0; c < 3; ++c) {
            a.at0[c] = in.adapt[i].at0[c];
            a.at1[c] = in.adapt[i].at1[c];
        }
        s.adapt.push_back(a);
    }
    if (existing && existing->adapt.size() > CAFFEINE_VEG_ADAPT_MAX && in.adapt_count >= CAFFEINE_VEG_ADAPT_MAX) {
        s.adapt.insert(s.adapt.end(), existing->adapt.begin() + CAFFEINE_VEG_ADAPT_MAX, existing->adapt.end());
    }
    s.densityPerHa = in.density_per_ha;
    s.radius = in.radius_m;
    s.priority = in.priority;
    s.minScale = in.min_scale;
    s.maxScale = in.max_scale;
    s.tilt = in.tilt;
    s.sinkM = in.sink_m;
    s.tintJitter = in.tint_jitter;
    for (int i = 0; i < 3; ++i) s.tint[i] = in.tint[i];
    s.maxDistance = in.max_distance_m;
    s.procedural = in.procedural != 0;
    s.painted = in.procedural == 2;
    s.visible = in.visible != 0;
    for (uint32_t i = 0; i < std::min<uint32_t>(in.rule_count, CAFFEINE_VEG_RULES_MAX); ++i) {
        Caffeine::Terrain::BiomeTerm term;
        term.mask = in.rules[i].mask;
        term.rise0 = in.rules[i].rise0;
        term.rise1 = in.rules[i].rise1;
        term.fall1 = in.rules[i].fall1;
        term.fall0 = in.rules[i].fall0;
        s.rules.push_back(term);
    }
    if (existing && existing->rules.size() > CAFFEINE_VEG_RULES_MAX && in.rule_count >= CAFFEINE_VEG_RULES_MAX) {
        s.rules.insert(s.rules.end(), existing->rules.begin() + CAFFEINE_VEG_RULES_MAX, existing->rules.end());
    }
    return s;
}

CaffeineResult keepVegRecord(CaffeineSession& session, CaffeineEntity entityId, Caffeine::Terrain::VegetationRecord&& record, uint32_t* out_record) {
    CaffeineSession::TerrainStrokeRecord kept;
    kept.entity = entityId;
    kept.kind = CaffeineSession::TerrainStrokeRecord::Kind::Vegetation;
    kept.vegRecord = std::move(record);
    session.context.markDirty();
    const uint32_t id = keepTerrainRecord(session, std::move(kept));
    if (out_record) *out_record = id;
    return CAFFEINE_OK;
}

}  // namespace

CaffeineResult caffeine_session_terrain_vegetation_enable(CaffeineSession* session, CaffeineEntity entityId, int enabled) {
    using namespace Caffeine;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    ECS::Entity entity;
    ECS::TerrainComponent* component = terrainOf(*session, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    cache.syncEntity(session->world, entity);
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    if (enabled) {
        if (!cache.enableVegetation(entity, *component)) return CAFFEINE_ERROR;
    } else {
        // The store stays in the cache (a scene undo finds it); the renderer stops drawing it.
        component->useVegetation = false;
        ++component->vegetationRevision;
    }
    session->context.markDirty();
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_vegetation(const CaffeineSession* session, CaffeineEntity entityId, CaffeineVegInfo* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    *out = CaffeineVegInfo{};
    out->enabled = component->useVegetation ? 1 : 0;
    if (const auto* veg = Terrain::TerrainCache::instance().vegetationFor(entity)) {
        out->species_count = static_cast<uint32_t>(veg->species().size());
        out->manual_instances = veg->manualCount();
        out->overrides = veg->overrideCount();
        out->seed = veg->seed();
    }
#ifdef CF_HAS_SDL3
    out->gpu_bytes = Render::TerrainVegetationGpu::instance().bytesFor(entity);
#endif
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_veg_gpu_stats(const CaffeineSession* session, CaffeineEntity entityId, CaffeineVegGpuStats* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    *out = CaffeineVegGpuStats{};
#ifdef CF_HAS_SDL3
    Render::VegetationGpuStats stats;
    if (!mutableSession.renderDevice || !Render::TerrainVegetationGpu::instance().readStats(mutableSession.renderDevice.get(), entity, stats)) {
        return CAFFEINE_NOT_FOUND;
    }
    out->groups = stats.groups;
    out->instances_before_culling = stats.instancesBeforeCulling;
    out->instances_drawn = stats.instancesDrawn;
    out->triangles_drawn = stats.trianglesDrawn;
    for (int i = 0; i < 4; ++i) {
        out->instances_by_level[i] = stats.instancesByLevel[i];
        out->triangles_by_level[i] = stats.trianglesByLevel[i];
    }
    return CAFFEINE_OK;
#else
    return CAFFEINE_NOT_FOUND;
#endif
}

CaffeineResult caffeine_session_terrain_veg_species(const CaffeineSession* session, CaffeineEntity entityId, uint32_t index, CaffeineVegSpecies* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    const Terrain::TerrainVegetation* veg = Terrain::TerrainCache::instance().vegetationFor(entity);
    if (!veg || index >= veg->species().size()) return CAFFEINE_NOT_FOUND;
    // Manual instances per species, counted once per revision of the vegetation, not once per species asked for.
    if (mutableSession.vegCountEntity != entityId || mutableSession.vegCountRevision != veg->revision()) {
        mutableSession.vegManualCounts.clear();
        for (const Terrain::VegetationInstance& instance : veg->allManual()) ++mutableSession.vegManualCounts[instance.species];
        mutableSession.vegCountEntity = entityId;
        mutableSession.vegCountRevision = veg->revision();
    }
    const Terrain::VegetationSpecies& species = veg->species()[index];
    const auto counted = mutableSession.vegManualCounts.find(species.uid);
    vegSpeciesToC(species, counted != mutableSession.vegManualCounts.end() ? counted->second : 0u, *out);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_veg_species_apply(CaffeineSession* session, CaffeineEntity entityId, const CaffeineVegSpecies* species,
                                                          uint32_t count, uint32_t merge_into, uint32_t* out_record, char* error, size_t error_size) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session || (!species && count > 0)) return CAFFEINE_INVALID_ARGUMENT;
    if (count > CAFFEINE_VEG_SPECIES_MAX) return CAFFEINE_INVALID_ARGUMENT;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    std::vector<Terrain::VegetationSpecies> list;
    for (uint32_t i = 0; i < count; ++i) list.push_back(vegSpeciesFromC(species[i], target.veg->speciesByUid(species[i].uid)));
    std::string reason;
    Terrain::VegetationRecord record = Terrain::editSpeciesFromText(*target.veg, Terrain::vegetationSpeciesToText(list), &reason);
    if (!reason.empty()) {
        copyReason(error, error_size, reason);
        return CAFFEINE_ERROR;
    }
    if (record.empty()) return CAFFEINE_OK;
    Terrain::TerrainCache::instance().commitVegetationEdit(target.entity, *target.component, record);
    session->context.markDirty();
    if (merge_into != 0) {
        auto found = session->terrainRecords.find(merge_into);
        if (found != session->terrainRecords.end() && found->second.entity == entityId &&
            found->second.kind == CaffeineSession::TerrainStrokeRecord::Kind::Vegetation && found->second.vegRecord.speciesChanged &&
            found->second.vegRecord.manual.empty() && found->second.vegRecord.overrides.empty() && record.manual.empty()) {
            // The same edit continuing (a slider being dragged): the record keeps its first `before`, takes the new `after`.
            session->terrainRecordBytes -= std::min(session->terrainRecordBytes, found->second.bytes());
            found->second.vegRecord.speciesAfter = record.speciesAfter;
            session->terrainRecordBytes += found->second.bytes();
            if (out_record) *out_record = merge_into;
            return CAFFEINE_OK;
        }
    }
    return keepVegRecord(*session, entityId, std::move(record), out_record);
}

CaffeineResult caffeine_session_terrain_veg_paint_begin(CaffeineSession* session, CaffeineEntity entityId, const CaffeineVegBrush* brush) {
    using namespace Caffeine;
    if (!session || !brush) return CAFFEINE_INVALID_ARGUMENT;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    auto& cache = Terrain::TerrainCache::instance();
    auto* heightmap = cache.heightmapFor(target.entity);
    if (!heightmap || heightmap->empty()) return CAFFEINE_NOT_FOUND;
    if (brush->tool < CAFFEINE_VEG_PAINT || brush->tool > CAFFEINE_VEG_UNCOVER) return CAFFEINE_INVALID_ARGUMENT;
    const bool needsSpecies = brush->tool == CAFFEINE_VEG_PAINT || brush->tool == CAFFEINE_VEG_REPLACE || brush->tool == CAFFEINE_VEG_COVER;
    if (needsSpecies && brush->species >= target.veg->species().size()) return CAFFEINE_INVALID_ARGUMENT;
    if (brush->only_species >= static_cast<int32_t>(target.veg->species().size())) return CAFFEINE_INVALID_ARGUMENT;

    Terrain::BrushPreset settings = presetFromC(brush->shape);
    Assets::AssetManager& manager = session->assetManager;
    manager.setProjectRoot(session->context.projectRootPath);
    manager.setAssetRoot(session->assetRoot);
    manager.setEngineAssetRoot(Assets::MeshCache::engineAssetsRoot());
    std::string error;
    if (!Terrain::resolveBrushStamp(
            settings,
            [&](const std::string& path) {
                const Assets::AssetReference ref = manager.resolveReference(path);
                return ref.ok() ? ref.absolutePath : std::string();
            },
            &error)) {
        return CAFFEINE_ERROR;
    }
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    Terrain::VegetationBrush vegBrush;
    vegBrush.shape = settings.brush;
    vegBrush.tool = static_cast<Terrain::VegetationTool>(brush->tool);
    vegBrush.species = brush->species;
    vegBrush.onlySpecies = brush->only_species;
    vegBrush.per100m2 = std::clamp(brush->per_100m2, 0.0f, 1000.0f);
    vegBrush.amount = brush->amount;
    for (int i = 0; i < 3; ++i) vegBrush.tint[i] = std::clamp(brush->tint[i], 0.0f, 1.0f);
    vegBrush.respectRules = brush->respect_rules != 0;
    session->terrainStroke.veg = std::make_unique<Terrain::VegetationStroke>(*target.veg, *heightmap, *target.component, vegBrush,
                                                                             cache.vegetationField(target.entity, *target.component));
    session->terrainStroke.veg->setMasks(cache.masksFor(target.entity));
    session->terrainStroke.vegRadius = std::max(settings.brush.radiusM, 0.1f);
    session->terrainStroke.entity = entityId;
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_veg_paint_also(CaffeineSession* session, uint32_t species) {
    using namespace Caffeine;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    if (!session->terrainStroke.veg || session->terrainStroke.veg->tool() != Terrain::VegetationTool::Cover) return CAFFEINE_NOT_FOUND;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, session->terrainStroke.entity, target); found != CAFFEINE_OK) return found;
    if (species >= target.veg->species().size()) return CAFFEINE_INVALID_ARGUMENT;
    session->terrainStroke.veg->alsoCover(species);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_veg_coverage(const CaffeineSession* session, CaffeineEntity entityId, uint32_t species, float x, float z,
                                                     float* out) {
    using namespace Caffeine;
    if (!session || !out) return CAFFEINE_INVALID_ARGUMENT;
    *out = 0.0f;
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(const_cast<CaffeineSession&>(*session), entityId, entity);
    if (!component) return CAFFEINE_NOT_FOUND;
    const Terrain::TerrainVegetation* veg = Terrain::TerrainCache::instance().vegetationFor(entity);
    if (!veg || species >= veg->species().size()) return CAFFEINE_NOT_FOUND;
    *out = veg->coverageAt(veg->species()[species].uid, x - component->worldSizeX * 0.5f, z - component->worldSizeZ * 0.5f);
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_veg_bake(CaffeineSession* session, CaffeineEntity entityId, uint32_t species, uint32_t* out_record) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    if (species >= target.veg->species().size()) return CAFFEINE_INVALID_ARGUMENT;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    auto& cache = Terrain::TerrainCache::instance();
    Terrain::VegetationRecord record = Terrain::bakeProcedural(*target.veg, species, cache.vegetationField(target.entity, *target.component),
                                                              target.component->worldSizeX, target.component->worldSizeZ);
    if (record.empty()) return CAFFEINE_OK;
    cache.commitVegetationEdit(target.entity, *target.component, record);
    return keepVegRecord(*session, entityId, std::move(record), out_record);
}

CaffeineResult caffeine_session_terrain_veg_rederive(CaffeineSession* session, CaffeineEntity entityId, uint32_t species, uint32_t* out_record) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    if (species >= target.veg->species().size()) return CAFFEINE_INVALID_ARGUMENT;
    if (session->terrainStroke.stroke || session->terrainStroke.paint || session->terrainStroke.veg || session->terrainStroke.mask) endTerrainStroke(*session, nullptr);
    Terrain::VegetationRecord record = Terrain::rederiveProcedural(*target.veg, species);
    if (record.empty()) return CAFFEINE_OK;
    Terrain::TerrainCache::instance().commitVegetationEdit(target.entity, *target.component, record);
    return keepVegRecord(*session, entityId, std::move(record), out_record);
}

CaffeineResult caffeine_session_terrain_veg_reseed(CaffeineSession* session, CaffeineEntity entityId, uint64_t seed, uint32_t* out_record) {
    using namespace Caffeine;
    if (out_record) *out_record = 0;
    if (!session) return CAFFEINE_INVALID_ARGUMENT;
    VegTarget target;
    if (const CaffeineResult found = vegTarget(*session, entityId, target); found != CAFFEINE_OK) return found;
    Terrain::VegetationRecord record = Terrain::reseed(*target.veg, seed);
    if (record.empty()) return CAFFEINE_OK;
    Terrain::TerrainCache::instance().commitVegetationEdit(target.entity, *target.component, record);
    return keepVegRecord(*session, entityId, std::move(record), out_record);
}

CaffeineResult caffeine_session_terrain_veg_instances(const CaffeineSession* session, CaffeineEntity entityId, double x, double z, float radius,
                                                      CaffeineVegInstance* out, uint32_t capacity, uint32_t* count) {
    using namespace Caffeine;
    if (count) *count = 0;
    if (!session || !count || (!out && capacity > 0)) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    ECS::Entity entity;
    const ECS::TerrainComponent* component = terrainOf(mutableSession, entityId, entity);
    if (!component || !component->useVegetation) return CAFFEINE_NOT_FOUND;
    auto& cache = Terrain::TerrainCache::instance();
    const Terrain::TerrainVegetation* veg = cache.vegetationFor(entity);
    if (!veg) return CAFFEINE_NOT_FOUND;
    const Mat4 world = Scene::computeWorldMatrix(mutableSession.world, entity);
    const Vec3 local = world.inverted().transformPoint(Vec3(static_cast<f32>(x), 0.0f, static_cast<f32>(z)));
    std::vector<Terrain::VegetationResolved> found;
    veg->resolveArea(local.x, local.z, std::max(radius, 0.0f), cache.vegetationField(entity, *component), found);
    *count = static_cast<uint32_t>(found.size());
    for (uint32_t i = 0; i < found.size() && i < capacity; ++i) {
        const Terrain::VegetationResolved& r = found[i];
        const Vec3 w = world.transformPoint(Vec3(r.x, r.y, r.z));
        out[i] = CaffeineVegInstance{};
        out[i].id = r.id;
        out[i].species = r.species;
        out[i].variant = r.variant;
        out[i].manual = r.manual ? 1 : 0;
        out[i].x = w.x;
        out[i].y = w.y;
        out[i].z = w.z;
        out[i].scale = r.scale;
        out[i].yaw = r.yaw;
    }
    return CAFFEINE_OK;
}

CaffeineResult caffeine_session_terrain_height(const CaffeineSession* session,
                                               CaffeineEntity entityId, float x, float z,
                                               float* out_height) {
    if (!session || !out_height) return CAFFEINE_INVALID_ARGUMENT;
    CaffeineSession& mutableSession = const_cast<CaffeineSession&>(*session);
    if (!entityAlive(mutableSession, entityId)) return CAFFEINE_NOT_FOUND;
    const Caffeine::ECS::Entity entity = entityOf(mutableSession, entityId);
    const auto* component = mutableSession.world.get<Caffeine::ECS::TerrainComponent>(entity);
    const auto* map = Caffeine::Terrain::TerrainCache::instance().heightmapFor(entity);
    if (!component || !map || map->empty()) return CAFFEINE_NOT_FOUND;
    const float u = std::clamp(x / component->worldSizeX, 0.0f, 1.0f);
    const float v = std::clamp(z / component->worldSizeZ, 0.0f, 1.0f);
    *out_height = map->sampleBilinear(u, v) * component->maxHeight;
    return CAFFEINE_OK;
}
