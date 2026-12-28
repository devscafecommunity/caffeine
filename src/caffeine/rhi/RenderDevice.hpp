// ============================================================================
// @file    RenderDevice.hpp
// @brief   Rendering Hardware Interface - Device abstraction over SDL_GPU
// @note    Part of rhi/ module - wraps SDL_GPU for portability
// ============================================================================
#pragma once

#include <atomic>
#include <vector>

#include "../core/Types.hpp"
#include "../math/Mat4.hpp"
#include "../math/Vec4.hpp"

#include <SDL3/SDL_gpu.h>
#include <SDL3/SDL_video.h>

namespace Caffeine::RHI {

class CommandBuffer;

struct RenderConfig {
    u32  width           = 1280;
    u32  height          = 720;
    bool vsync           = true;
    bool tripleBuffering = true;
    const char* windowTitle = "Caffeine Engine";
};

enum class TextureFormat : u32 {
    Invalid            = SDL_GPU_TEXTUREFORMAT_INVALID,
    R8G8B8A8_UNORM     = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM,
    B8G8R8A8_UNORM     = SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM,
    R8_UNORM           = SDL_GPU_TEXTUREFORMAT_R8_UNORM,
    /// 2-channel UNORM. Photon G-buffer: octahedral normal (RG16) and material
    /// parameters (RG8) both live in this format.
    R8G8_UNORM         = SDL_GPU_TEXTUREFORMAT_R8G8_UNORM,
    R16_FLOAT          = SDL_GPU_TEXTUREFORMAT_R16_FLOAT,
    R16G16_UNORM       = SDL_GPU_TEXTUREFORMAT_R16G16_UNORM,
    /// Two half floats. Used by the probe (DDGI) moments buffer.
    R16G16_FLOAT       = SDL_GPU_TEXTUREFORMAT_R16G16_FLOAT,
    R16G16B16A16_FLOAT = SDL_GPU_TEXTUREFORMAT_R16G16B16A16_FLOAT,
    R32_FLOAT          = SDL_GPU_TEXTUREFORMAT_R32_FLOAT,
    R32G32B32A32_FLOAT = SDL_GPU_TEXTUREFORMAT_R32G32B32A32_FLOAT,
    /// HDR irradiance probe storage (no sign, no alpha) used by the
    /// multi-bounce feedback buffer S(t-1).
    R11G11B10_UFLOAT   = SDL_GPU_TEXTUREFORMAT_R11G11B10_UFLOAT,
    D16_UNORM          = SDL_GPU_TEXTUREFORMAT_D16_UNORM,
    D24_UNORM          = SDL_GPU_TEXTUREFORMAT_D24_UNORM,
    D32_FLOAT          = SDL_GPU_TEXTUREFORMAT_D32_FLOAT,
    R8G8B8A8_UNORM_SRGB = SDL_GPU_TEXTUREFORMAT_R8G8B8A8_UNORM_SRGB,
    B8G8R8A8_UNORM_SRGB = SDL_GPU_TEXTUREFORMAT_B8G8R8A8_UNORM_SRGB,
};

enum class TextureUsage : u32 {
    Sampler      = SDL_GPU_TEXTUREUSAGE_SAMPLER,
    ColorTarget  = SDL_GPU_TEXTUREUSAGE_COLOR_TARGET,
    DepthStencil = SDL_GPU_TEXTUREUSAGE_DEPTH_STENCIL_TARGET,
    StorageRead  = SDL_GPU_TEXTUREUSAGE_GRAPHICS_STORAGE_READ,
    ComputeRead  = SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_READ,
    ComputeWrite = SDL_GPU_TEXTUREUSAGE_COMPUTE_STORAGE_WRITE,
};

inline TextureUsage operator|(TextureUsage a, TextureUsage b) {
    return static_cast<TextureUsage>(static_cast<u32>(a) | static_cast<u32>(b));
}

inline u32 operator&(TextureUsage a, TextureUsage b) {
    return static_cast<u32>(a) & static_cast<u32>(b);
}

enum class BufferUsage : u8 {
    Vertex,
    Index,
    Uniform,
    Storage,       // read-only compute storage (legacy name)
    StorageRead,
    StorageWrite,
    StorageReadWrite,
    TransferSrc,
    TransferDst,
    /// Draw / dispatch arguments written by the CPU (`IndirectDrawArgs`, `IndirectIndexedDrawArgs`,
    /// `IndirectDispatchArgs`).
    Indirect,
    /// Arguments built by a compute pass (GPU culling): indirect + compute storage write.
    IndirectWrite,
    /// A vertex buffer a compute pass fills (compacted instance lists): vertex + compute storage write.
    VertexWrite,
    /// An index buffer a compute pass fills (compacted Micromesh cuts): index + compute storage write.
    IndexWrite,
    /// Read-only storage buffer for the vertex and fragment stages (instance and cluster data).
    GraphicsStorage,
    /// Graphics storage buffer that a compute pass also fills (visible-instance lists).
    GraphicsStorageWrite
};

/// Arguments of `CommandBuffer::drawIndirect` (same layout as `SDL_GPUIndirectDrawCommand`).
struct IndirectDrawArgs {
    u32 vertexCount = 0;
    u32 instanceCount = 1;
    u32 firstVertex = 0;
    u32 firstInstance = 0;
};

/// Arguments of `CommandBuffer::drawIndexedIndirect` (same layout as `SDL_GPUIndexedIndirectDrawCommand`).
struct IndirectIndexedDrawArgs {
    u32 indexCount = 0;
    u32 instanceCount = 1;
    u32 firstIndex = 0;
    i32 vertexOffset = 0;
    u32 firstInstance = 0;
};

/// Arguments of `CommandBuffer::dispatchIndirect`.
struct IndirectDispatchArgs {
    u32 x = 1;
    u32 y = 1;
    u32 z = 1;
};

/// What the device can do beyond plain draws: the features GPU-driven rendering needs. SDL3 GPU
/// has indirect draws, graphics storage buffers and compute on Vulkan, D3D12 and Metal; it has no
/// mesh shaders and no portable 64-bit atomics (see doppio/docs/graphics-roadmap.md).
struct DeviceCapabilities {
    bool indirectDraw = false;
    bool indirectDispatch = false;
    bool graphicsStorageBuffers = false;
    bool computeStorageWrite = false;
    bool meshShaders = false;
    bool atomics64 = false;
    /// Most draws one indirect call can carry (1 where the backend has no multi-draw).
    u32 maxIndirectDrawCount = 1;
};

enum class ShaderStage : u8 {
    Vertex   = SDL_GPU_SHADERSTAGE_VERTEX,
    Fragment = SDL_GPU_SHADERSTAGE_FRAGMENT
};

enum class FillMode : u8 {
    Fill = SDL_GPU_FILLMODE_FILL,
    Line = SDL_GPU_FILLMODE_LINE,
};

enum class ShaderBytecodeFormat : u8 {
    SPIRV,
    DXBC,
    MSL,
    Metallib,
};

enum class VertexFormat : u8 {
    Float2,
    Float3,
    Float4,
};

struct VertexAttributeDesc {
    u32         location   = 0;
    u32         bufferSlot = 0;
    VertexFormat format    = VertexFormat::Float3;
    u32         offset     = 0;
};

struct VertexBufferLayoutDesc {
    u32  slot        = 0;
    u32  stride      = 0;
    bool perInstance = false;
};

enum class BlendMode : u8 {
    None,
    Alpha,          // src.a, 1 - src.a
    Premultiplied,  // 1, 1 - src.a
    Additive,       // 1, 1
    Min,            // min(src, dst): order-independent nearest-depth for shadow maps
};

/// Maximum number of colour attachments in one render pass. All SDL_GPU
/// backends guarantee at least four attachments; the Photon G-buffer needs two
/// (albedo + octahedral normal) and the material packing can use a third.
inline constexpr u32 kMaxColorTargets = 4;

struct GraphicsPipelineDesc {
    /// Zero vertex buffers is valid: the vertex shader builds positions from gl_VertexIndex.
    const VertexBufferLayoutDesc* vertexBuffers = nullptr;
    u32 numVertexBuffers = 0;
    const VertexAttributeDesc* attributes = nullptr;
    u32 numAttributes = 0;
    /// Colour format of attachment 0 (the presented / primary target).
    TextureFormat colorFormat = TextureFormat::R8G8B8A8_UNORM;
    /// Formats of attachments 1..N-1. Only read when numColorTargets > 1.
    TextureFormat extraColorFormats[kMaxColorTargets - 1] = {};
    /// Number of colour attachments, clamped to [1, kMaxColorTargets].
    /// All attachments share `blendMode`; MRT G-buffer passes use BlendMode::None.
    u32 numColorTargets = 1;
    TextureFormat depthFormat = TextureFormat::D32_FLOAT;
    bool depthTest  = true;
    bool depthWrite = true;
    /// Legacy flag; equivalent to blendMode = Alpha.
    bool enableBlend = false;
    BlendMode blendMode = BlendMode::None;
    /// False leaves every colour attachment as it is (a depth pass inside a colour pass).
    bool colorWrite = true;
    FillMode fillMode = FillMode::Fill;
};

struct SamplerDesc {
    bool linearFilter = true;
    bool clampToEdge  = true;
    /// > 1 enables anisotropic filtering (clamped to 16).
    f32  maxAnisotropy = 1.0f;
};

enum class TextureType : u8 {
    Texture2D,
    /// 2D array; `depth` is the layer count. Used as the clipmap fallback on
    /// backends without 3D texture support.
    Texture2DArray,
    /// Volumetric texture; `depth` is the slice count. Used by the far-field
    /// clipmap (material + radiance volumes).
    Texture3D,
    Cube,
};

struct Texture {
    SDL_GPUTexture* handle = nullptr;
    u32           width    = 0;
    u32           height   = 0;
    u32           depth    = 1;
    TextureFormat format   = TextureFormat::Invalid;
    TextureType   type     = TextureType::Texture2D;
};

struct Buffer {
    SDL_GPUBuffer* handle = nullptr;
    u64          size     = 0;
    BufferUsage  usage    = BufferUsage::Vertex;
};

struct Shader {
    SDL_GPUShader* handle = nullptr;
    ShaderStage    stage  = ShaderStage::Vertex;
};

struct Pipeline {
    SDL_GPUGraphicsPipeline* handle = nullptr;
};

struct ComputePipeline {
    SDL_GPUComputePipeline* handle = nullptr;
};

struct ComputePipelineDesc {
    const u8* code = nullptr;
    usize codeSize = 0;
    const char* entryPoint = "main";
    ShaderBytecodeFormat format = ShaderBytecodeFormat::SPIRV;
    u32 threadCountX = 8;
    u32 threadCountY = 8;
    u32 threadCountZ = 1;
    u32 numSamplers = 0;
    u32 numReadonlyStorageTextures = 0;
    u32 numReadwriteStorageTextures = 0;
    u32 numReadonlyStorageBuffers = 0;
    u32 numReadwriteStorageBuffers = 0;
    u32 numUniformBuffers = 1;
};

struct Sampler {
    SDL_GPUSampler* handle = nullptr;
};

struct TextureDesc {
    u32           width     = 1;
    u32           height    = 1;
    /// 3D slice count (Texture3D) or array layer count (Texture2DArray).
    /// Ignored for Texture2D / Cube.
    u32           depth     = 1;
    TextureFormat format    = TextureFormat::R8G8B8A8_UNORM;
    TextureUsage  usage     = TextureUsage::Sampler;
    u32           mipLevels = 1;
    TextureType   type      = TextureType::Texture2D;
};

struct BufferDesc {
    u64         size = 0;
    const char* name = nullptr;
};

struct ShaderDesc {
    const u8*   code       = nullptr;
    usize       codeSize   = 0;
    const char* entryPoint = "main";
    ShaderStage stage      = ShaderStage::Vertex;
    ShaderBytecodeFormat format = ShaderBytecodeFormat::SPIRV;
    u32 numSamplers        = 0;
    u32 numStorageTextures = 0;
    u32 numStorageBuffers  = 0;
    u32 numUniformBuffers  = 0;
};

struct DrawCommand {
    Pipeline* pipeline      = nullptr;
    Buffer*   vertices      = nullptr;
    Buffer*   indices       = nullptr;
    Texture*  texture       = nullptr;
    u32       indexCount     = 0;
    u32       firstIndex    = 0;
    u32       instanceCount = 1;
    Mat4      transform     = Mat4::identity();
    Vec4      tint          = {1.0f, 1.0f, 1.0f, 1.0f};
    i32       sortKey       = 0;
};

struct RenderPassDesc {
    Texture* colorTarget = nullptr;  // nullptr = swapchain (attachment 0 only)
    /// Additional colour attachments 1..N-1 for MRT. Ignored unless
    /// `numColorTargets` > 1. The swapchain can only be attachment 0.
    Texture* extraColorTargets[kMaxColorTargets - 1] = {};
    /// Total colour attachments, clamped to [1, kMaxColorTargets].
    u32      numColorTargets = 1;
    Texture* depthTarget = nullptr;
    u32      colorMipLevel = 0;
    u32      colorLayer    = 0;      // cubemap face / array layer
    f32  clearColor[4] = {0.0f, 0.0f, 0.0f, 1.0f};
    /// Per-attachment clear colours for MRT (entries 1..N-1). When false every
    /// attachment uses `clearColor`; when true, attachment 0 still uses
    /// `clearColor` and the others use `extraClearColors`.
    bool usePerTargetClear = false;
    f32  extraClearColors[kMaxColorTargets - 1][4] = {};
    /// Keep the existing color contents instead of clearing them.
    bool loadColor     = false;
    bool clearDepth    = false;
    f32  depthValue    = 1.0f;
    bool cycle         = false;
};

// ============================================================================
// @brief  Main render device — abstracts SDL_GPUDevice, swapchain, and
//         resource management. Game code uses this instead of SDL_GPU directly.
// ============================================================================
class RenderDevice {
public:
    RenderDevice() = default;
    ~RenderDevice();

    RenderDevice(const RenderDevice&) = delete;
    RenderDevice& operator=(const RenderDevice&) = delete;
    RenderDevice(RenderDevice&&) = delete;
    RenderDevice& operator=(RenderDevice&&) = delete;

    /// A number unique to this device in the process (never reused), to tell GPU objects of one device from another's.
    u64 serial() const { return m_serial; }

    bool init(SDL_Window* window, const RenderConfig& config = {});
    /// Headless/offscreen device: no swapchain, only beginOffscreen()/readTexture().
    bool initOffscreen(const RenderConfig& config = {});
    void shutdown();

    CommandBuffer* beginFrame();
    void           endFrame(CommandBuffer* cmd);

    /// Command buffer with no swapchain image (thumbnails, captures, tests). Uploads issued
    /// while it is active are recorded into it.
    CommandBuffer* beginOffscreen();
    /// Submits `cmd` and waits for the GPU to finish it.
    /// Submits the offscreen command without waiting for GPU idle. Callers must
    /// follow it with a readback copy; once that fence signals, call
    /// releaseOffscreenResources() to free upload/retire buffers.
    void           endOffscreen(CommandBuffer* cmd);
    void           releaseOffscreenResources();
    /// Reads mip 0 of a 4-byte-per-pixel colour texture back to the CPU. Blocks.
    bool readTexture(Texture* texture, std::vector<u8>& outPixels);
    /// Reads a buffer back to the CPU (blocks). For tests, tools and GPU-driven debugging.
    /// Copies the buffer (or its first `bytes` bytes) back to the CPU and waits for it.
    bool readBuffer(Buffer* buffer, std::vector<u8>& out, u64 bytes = 0);
    /// What GPU-driven rendering can rely on (all false before `init`).
    DeviceCapabilities capabilities() const;

    Texture* createTexture(const TextureDesc& desc);
    Shader*  createShader(const ShaderDesc& desc);
    Buffer*  createBuffer(const BufferDesc& desc, BufferUsage usage);
    Pipeline* createGraphicsPipeline(Shader* vertexShader, Shader* fragmentShader,
                                     const GraphicsPipelineDesc& desc);
    ComputePipeline* createComputePipeline(const ComputePipelineDesc& desc);
    void destroyComputePipeline(ComputePipeline* pipeline);
    Sampler* createSampler(const SamplerDesc& desc = {});

    bool uploadBuffer(Buffer* buffer, const void* data, u64 size, u64 offset = 0);
    bool uploadTexture(Texture* texture, const void* pixels, u32 width, u32 height,
                       u32 bytesPerPixel = 4, u32 mipLevel = 0);
    /// Uploads a dense 3D sub-volume (`width * height * depth` texels) into a
    /// Texture3D. Data is laid out slice-major, rows top-to-bottom.
    bool uploadTexture3D(Texture* texture, const void* pixels, u32 width, u32 height,
                         u32 depth, u32 bytesPerPixel = 4, u32 mipLevel = 0);
    /// Uploads one slice (`layer`) of a Texture2DArray at a mip level.
    bool uploadTextureLayer(Texture* texture, const void* pixels, u32 width, u32 height, u32 layer,
                            u32 bytesPerPixel = 4, u32 mipLevel = 0);
    /// Uploads a `width` x `height` rectangle whose top-left corner is (`x`, `y`) into a 2D texture (mip 0 by default).
    bool uploadTextureRect(Texture* texture, const void* pixels, u32 x, u32 y, u32 width, u32 height,
                           u32 bytesPerPixel = 4, u32 mipLevel = 0);

    void destroyTexture(Texture* tex);
    void destroyShader(Shader* shader);
    void destroyBuffer(Buffer* buf);
    void destroyPipeline(Pipeline* pipeline);
    void destroySampler(Sampler* sampler);

    u32  backbufferWidth()  const { return m_config.width; }
    u32  backbufferHeight() const { return m_config.height; }
    bool isVSync()          const { return m_config.vsync; }
    bool isInitialized()    const { return m_device != nullptr; }

    SDL_GPUDevice* nativeDevice() const { return m_device; }
    SDL_Window*    nativeWindow() const { return m_window; }
    const RenderConfig& config() const { return m_config; }

private:
    static u64 nextSerial() {
        static std::atomic<u64> counter{0};
        return ++counter;
    }
    u64 m_serial = nextSerial();
    SDL_GPUDevice* m_device     = nullptr;
    SDL_Window*    m_window     = nullptr;
    RenderConfig   m_config;
    u32            m_frameIndex = 0;
    CommandBuffer* m_activeFrameCmd = nullptr;
    SDL_GPUTransferBuffer* m_pendingTransfers[3][32]{};
    u32 m_pendingTransferCounts[3]{};

    static constexpr u32 MAX_FRAMES_IN_FLIGHT = 3;

    void releasePendingTransfers(u32 slot);
    void retireGpuTexture(SDL_GPUTexture* handle);
    void releaseRetiredTextures(u32 slot);
    bool uploadTextureVolume(Texture* texture, const void* pixels, u32 width, u32 height,
                             u32 depth, u32 bytesPerPixel, u32 mipLevel, u32 layer = 0, u32 x = 0, u32 y = 0);

    std::vector<SDL_GPUTexture*> m_retiredTextures[MAX_FRAMES_IN_FLIGHT];
};

}  // namespace Caffeine::RHI
