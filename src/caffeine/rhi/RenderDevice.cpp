// ============================================================================
// @file    RenderDevice.cpp
// @brief   RenderDevice implementation
// ============================================================================
#include "RenderDevice.hpp"
#include "CommandBuffer.hpp"

#include <SDL3/SDL.h>
#include <SDL3/SDL_gpu.h>

#include <cstring>

namespace Caffeine::RHI {

RenderDevice::~RenderDevice() {
    shutdown();
}

bool RenderDevice::init(SDL_Window* window, const RenderConfig& config) {
    if (m_device) {
        return false;
    }
    if (!window) {
        return false;
    }

    m_config = config;
    m_window = window;

    m_device = SDL_CreateGPUDevice(
        SDL_GPU_SHADERFORMAT_SPIRV | SDL_GPU_SHADERFORMAT_DXIL | SDL_GPU_SHADERFORMAT_MSL,
        false,
        nullptr
    );

    if (!m_device) {
        return false;
    }

    if (!SDL_ClaimWindowForGPUDevice(m_device, m_window)) {
        SDL_DestroyGPUDevice(m_device);
        m_device = nullptr;
        return false;
    }

    if (config.vsync) {
        SDL_SetGPUSwapchainParameters(m_device, m_window,
            SDL_GPU_SWAPCHAINCOMPOSITION_SDR,
            SDL_GPU_PRESENTMODE_VSYNC);
    } else {
        SDL_SetGPUSwapchainParameters(m_device, m_window,
            SDL_GPU_SWAPCHAINCOMPOSITION_SDR,
            SDL_GPU_PRESENTMODE_IMMEDIATE);
    }

    m_frameIndex = 0;
    return true;
}

bool RenderDevice::initOffscreen(const RenderConfig& config) {
    if (m_device) {
        return false;
    }

    m_config = config;
    m_window = nullptr;
    m_device = SDL_CreateGPUDevice(
        SDL_GPU_SHADERFORMAT_SPIRV | SDL_GPU_SHADERFORMAT_DXIL | SDL_GPU_SHADERFORMAT_MSL,
        false,
        nullptr
    );
    if (!m_device) {
        return false;
    }
    m_frameIndex = 0;
    return true;
}

void RenderDevice::shutdown() {
    if (!m_device) {
        return;
    }

    SDL_WaitForGPUIdle(m_device);
    for (u32 i = 0; i < MAX_FRAMES_IN_FLIGHT; ++i) {
        releasePendingTransfers(i);
        releaseRetiredTextures(i);
    }
    m_activeFrameCmd = nullptr;

    if (m_window) {
        SDL_ReleaseWindowFromGPUDevice(m_device, m_window);
    }

    SDL_DestroyGPUDevice(m_device);
    m_device = nullptr;
    m_window = nullptr;
    m_frameIndex = 0;
}

CommandBuffer* RenderDevice::beginFrame() {
    if (!m_device) {
        return nullptr;
    }

    auto* cmd = new CommandBuffer();
    cmd->acquire(m_device);

    if (!cmd->nativeHandle()) {
        delete cmd;
        return nullptr;
    }

    SDL_GPUTexture* swapchainTexture = nullptr;
    u32 swapW = 0, swapH = 0;
    if (!SDL_WaitAndAcquireGPUSwapchainTexture(
            cmd->nativeHandle(), m_window, &swapchainTexture, &swapW, &swapH)) {
        cmd->submit();
        delete cmd;
        return nullptr;
    }

    if (!swapchainTexture) {
        cmd->submit();
        delete cmd;
        return nullptr;
    }

    cmd->m_swapchainTexture = swapchainTexture;
    m_activeFrameCmd = cmd;

    return cmd;
}

void RenderDevice::releasePendingTransfers(u32 slot) {
    if (!m_device || slot >= MAX_FRAMES_IN_FLIGHT) return;
    for (u32 i = 0; i < m_pendingTransferCounts[slot]; ++i) {
        if (m_pendingTransfers[slot][i]) {
            SDL_ReleaseGPUTransferBuffer(m_device, m_pendingTransfers[slot][i]);
            m_pendingTransfers[slot][i] = nullptr;
        }
    }
    m_pendingTransferCounts[slot] = 0;
}

CommandBuffer* RenderDevice::beginOffscreen() {
    if (!m_device) return nullptr;
    auto* cmd = new CommandBuffer();
    cmd->acquire(m_device);
    if (!cmd->nativeHandle()) {
        delete cmd;
        return nullptr;
    }
    m_activeFrameCmd = cmd;
    return cmd;
}

void RenderDevice::endOffscreen(CommandBuffer* cmd) {
    if (!cmd) return;
    if (cmd->isInRenderPass()) cmd->endRenderPass();
    cmd->submit();
    if (m_activeFrameCmd == cmd) m_activeFrameCmd = nullptr;
    delete cmd;
    // Do not wait for GPU idle here: this runs on the UI thread and the CAPI
    // keeps one offscreen frame in flight. Its readback fence (submitted after
    // this command) marks both commands complete; releaseOffscreenResources()
    // then frees the upload buffers without stalling the editor.
}

void RenderDevice::releaseOffscreenResources() {
    if (!m_device) return;
    for (u32 slot = 0; slot < MAX_FRAMES_IN_FLIGHT; ++slot) {
        releasePendingTransfers(slot);
        releaseRetiredTextures(slot);
    }
}

bool RenderDevice::readTexture(Texture* texture, std::vector<u8>& outPixels) {
    if (!m_device || !texture || !texture->handle || texture->width == 0 || texture->height == 0) {
        return false;
    }
    const u32 size = texture->width * texture->height * 4u;
    SDL_GPUTransferBufferCreateInfo info{};
    info.usage = SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD;
    info.size = size;
    SDL_GPUTransferBuffer* transfer = SDL_CreateGPUTransferBuffer(m_device, &info);
    if (!transfer) return false;

    SDL_GPUCommandBuffer* cmd = SDL_AcquireGPUCommandBuffer(m_device);
    if (!cmd) {
        SDL_ReleaseGPUTransferBuffer(m_device, transfer);
        return false;
    }
    SDL_GPUCopyPass* copy = SDL_BeginGPUCopyPass(cmd);
    SDL_GPUTextureRegion src{};
    src.texture = texture->handle;
    src.w = texture->width;
    src.h = texture->height;
    src.d = 1;
    SDL_GPUTextureTransferInfo dst{};
    dst.transfer_buffer = transfer;
    dst.pixels_per_row = texture->width;
    dst.rows_per_layer = texture->height;
    SDL_DownloadFromGPUTexture(copy, &src, &dst);
    SDL_EndGPUCopyPass(copy);
    SDL_GPUFence* fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
    if (fence) {
        SDL_WaitForGPUFences(m_device, true, &fence, 1);
        SDL_ReleaseGPUFence(m_device, fence);
    } else {
        SDL_WaitForGPUIdle(m_device);
    }

    const void* mapped = SDL_MapGPUTransferBuffer(m_device, transfer, false);
    if (!mapped) {
        SDL_ReleaseGPUTransferBuffer(m_device, transfer);
        return false;
    }
    outPixels.resize(size);
    std::memcpy(outPixels.data(), mapped, size);
    SDL_UnmapGPUTransferBuffer(m_device, transfer);
    SDL_ReleaseGPUTransferBuffer(m_device, transfer);
    return true;
}

bool RenderDevice::readBuffer(Buffer* buffer, std::vector<u8>& out, u64 bytes) {
    if (!m_device || !buffer || !buffer->handle || buffer->size == 0) return false;
    const u64 size = bytes == 0 ? buffer->size : std::min<u64>(bytes, buffer->size);
    SDL_GPUTransferBufferCreateInfo info{};
    info.usage = SDL_GPU_TRANSFERBUFFERUSAGE_DOWNLOAD;
    info.size = static_cast<Uint32>(size);
    SDL_GPUTransferBuffer* transfer = SDL_CreateGPUTransferBuffer(m_device, &info);
    if (!transfer) return false;
    SDL_GPUCommandBuffer* cmd = SDL_AcquireGPUCommandBuffer(m_device);
    if (!cmd) {
        SDL_ReleaseGPUTransferBuffer(m_device, transfer);
        return false;
    }
    SDL_GPUCopyPass* copy = SDL_BeginGPUCopyPass(cmd);
    SDL_GPUBufferRegion region{};
    region.buffer = buffer->handle;
    region.size = static_cast<Uint32>(size);
    SDL_GPUTransferBufferLocation location{};
    location.transfer_buffer = transfer;
    SDL_DownloadFromGPUBuffer(copy, &region, &location);
    SDL_EndGPUCopyPass(copy);
    SDL_GPUFence* fence = SDL_SubmitGPUCommandBufferAndAcquireFence(cmd);
    if (fence) {
        SDL_WaitForGPUFences(m_device, true, &fence, 1);
        SDL_ReleaseGPUFence(m_device, fence);
    } else {
        SDL_WaitForGPUIdle(m_device);
    }
    const void* mapped = SDL_MapGPUTransferBuffer(m_device, transfer, false);
    if (!mapped) {
        SDL_ReleaseGPUTransferBuffer(m_device, transfer);
        return false;
    }
    out.resize(static_cast<size_t>(size));
    std::memcpy(out.data(), mapped, out.size());
    SDL_UnmapGPUTransferBuffer(m_device, transfer);
    SDL_ReleaseGPUTransferBuffer(m_device, transfer);
    return true;
}

DeviceCapabilities RenderDevice::capabilities() const {
    DeviceCapabilities caps;
    if (!m_device) return caps;
    // SDL3 GPU exposes these on every backend it supports; it has no mesh shaders and no portable
    // 64-bit atomics, so Micromeshes use hardware indirect draws and 32-bit atomics only.
    caps.indirectDraw = true;
    caps.indirectDispatch = true;
    caps.graphicsStorageBuffers = true;
    caps.computeStorageWrite = true;
    caps.maxIndirectDrawCount = 65535;
    return caps;
}

void RenderDevice::endFrame(CommandBuffer* cmd) {
    if (!cmd) {
        return;
    }

    if (cmd->isInRenderPass()) {
        cmd->endRenderPass();
    }

    cmd->submit();
    if (m_activeFrameCmd == cmd) {
        m_activeFrameCmd = nullptr;
    }
    delete cmd;

    // Release transfer buffers from the frame that just retired (3 frames ago).
    m_frameIndex = (m_frameIndex + 1) % MAX_FRAMES_IN_FLIGHT;
    releasePendingTransfers(m_frameIndex);
    releaseRetiredTextures(m_frameIndex);
}

Texture* RenderDevice::createTexture(const TextureDesc& desc) {
    if (!m_device) {
        return nullptr;
    }

    SDL_GPUTextureType sdlType = SDL_GPU_TEXTURETYPE_2D;
    u32 slices = 1;
    switch (desc.type) {
        case TextureType::Texture2DArray:
            sdlType = SDL_GPU_TEXTURETYPE_2D_ARRAY;
            slices = desc.depth < 1 ? 1 : desc.depth;
            break;
        case TextureType::Texture3D:
            sdlType = SDL_GPU_TEXTURETYPE_3D;
            slices = desc.depth < 1 ? 1 : desc.depth;
            break;
        case TextureType::Cube:
            sdlType = SDL_GPU_TEXTURETYPE_CUBE;
            slices = 6;
            break;
        case TextureType::Texture2D:
        default:
            sdlType = SDL_GPU_TEXTURETYPE_2D;
            slices = 1;
            break;
    }

    SDL_GPUTextureCreateInfo texInfo{};
    texInfo.type = sdlType;
    texInfo.format = static_cast<SDL_GPUTextureFormat>(desc.format);
    texInfo.usage = static_cast<SDL_GPUTextureUsageFlags>(desc.usage);
    texInfo.width = desc.width;
    texInfo.height = desc.height;
    texInfo.layer_count_or_depth = slices;
    texInfo.num_levels = desc.mipLevels < 1 ? 1 : desc.mipLevels;
    texInfo.sample_count = SDL_GPU_SAMPLECOUNT_1;

    SDL_GPUTexture* gpuTex = SDL_CreateGPUTexture(m_device, &texInfo);
    if (!gpuTex) {
        return nullptr;
    }

    auto* tex = new Texture();
    tex->handle = gpuTex;
    tex->width = desc.width;
    tex->height = desc.height;
    tex->depth = slices;
    tex->format = desc.format;
    tex->type = desc.type;
    return tex;
}

Shader* RenderDevice::createShader(const ShaderDesc& desc) {
    if (!m_device || !desc.code || desc.codeSize == 0) {
        return nullptr;
    }

    SDL_GPUShaderCreateInfo shaderInfo{};
    shaderInfo.code = desc.code;
    shaderInfo.code_size = desc.codeSize;
    shaderInfo.entrypoint = desc.entryPoint;
    shaderInfo.stage = static_cast<SDL_GPUShaderStage>(desc.stage);
    switch (desc.format) {
        case ShaderBytecodeFormat::DXBC:
            shaderInfo.format = SDL_GPU_SHADERFORMAT_DXBC;
            break;
        case ShaderBytecodeFormat::MSL:
            shaderInfo.format = SDL_GPU_SHADERFORMAT_MSL;
            break;
        case ShaderBytecodeFormat::Metallib:
            shaderInfo.format = SDL_GPU_SHADERFORMAT_METALLIB;
            break;
        case ShaderBytecodeFormat::SPIRV:
        default:
            shaderInfo.format = SDL_GPU_SHADERFORMAT_SPIRV;
            break;
    }
    shaderInfo.num_samplers = desc.numSamplers;
    shaderInfo.num_storage_textures = desc.numStorageTextures;
    shaderInfo.num_storage_buffers = desc.numStorageBuffers;
    shaderInfo.num_uniform_buffers = desc.numUniformBuffers;

    SDL_GPUShader* gpuShader = SDL_CreateGPUShader(m_device, &shaderInfo);
    if (!gpuShader) {
        return nullptr;
    }

    auto* shader = new Shader();
    shader->handle = gpuShader;
    shader->stage = desc.stage;
    return shader;
}

static SDL_GPUBufferUsageFlags toSDLBufferUsage(BufferUsage usage) {
    switch (usage) {
        case BufferUsage::Vertex:  return SDL_GPU_BUFFERUSAGE_VERTEX;
        case BufferUsage::Index:   return SDL_GPU_BUFFERUSAGE_INDEX;
        case BufferUsage::Storage:
        case BufferUsage::StorageRead: return SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ;
        case BufferUsage::StorageWrite: return SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        case BufferUsage::StorageReadWrite:
            return SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_READ |
                   SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        case BufferUsage::VertexWrite:
            return SDL_GPU_BUFFERUSAGE_VERTEX | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        case BufferUsage::IndexWrite:
            return SDL_GPU_BUFFERUSAGE_INDEX | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        case BufferUsage::Indirect: return SDL_GPU_BUFFERUSAGE_INDIRECT;
        case BufferUsage::IndirectWrite:
            return SDL_GPU_BUFFERUSAGE_INDIRECT | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        case BufferUsage::GraphicsStorage: return SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ;
        case BufferUsage::GraphicsStorageWrite:
            return SDL_GPU_BUFFERUSAGE_GRAPHICS_STORAGE_READ | SDL_GPU_BUFFERUSAGE_COMPUTE_STORAGE_WRITE;
        default:                   return SDL_GPU_BUFFERUSAGE_VERTEX;
    }
}

Buffer* RenderDevice::createBuffer(const BufferDesc& desc, BufferUsage usage) {
    if (!m_device || desc.size == 0) {
        return nullptr;
    }

    SDL_GPUBufferCreateInfo bufInfo{};
    bufInfo.usage = toSDLBufferUsage(usage);
    bufInfo.size = static_cast<Uint32>(desc.size);

    SDL_GPUBuffer* gpuBuf = SDL_CreateGPUBuffer(m_device, &bufInfo);
    if (!gpuBuf) {
        return nullptr;
    }

    auto* buf = new Buffer();
    buf->handle = gpuBuf;
    buf->size = desc.size;
    buf->usage = usage;
    return buf;
}

void RenderDevice::retireGpuTexture(SDL_GPUTexture* handle) {
    if (!handle) return;
    if (!m_device) return;
    m_retiredTextures[m_frameIndex].push_back(handle);
}

void RenderDevice::releaseRetiredTextures(u32 slot) {
    if (slot >= MAX_FRAMES_IN_FLIGHT) return;
    for (SDL_GPUTexture* handle : m_retiredTextures[slot]) {
        if (m_device && handle) SDL_ReleaseGPUTexture(m_device, handle);
    }
    m_retiredTextures[slot].clear();
}

void RenderDevice::destroyTexture(Texture* tex) {
    if (!tex) return;
    if (tex->handle) {
        retireGpuTexture(tex->handle);
        tex->handle = nullptr;
    }
    delete tex;
}

void RenderDevice::destroyShader(Shader* shader) {
    if (!shader) return;
    if (m_device && shader->handle) {
        SDL_ReleaseGPUShader(m_device, shader->handle);
    }
    delete shader;
}

void RenderDevice::destroyBuffer(Buffer* buf) {
    if (!buf) return;
    if (m_device && buf->handle) {
        SDL_ReleaseGPUBuffer(m_device, buf->handle);
    }
    delete buf;
}

static SDL_GPUVertexElementFormat toSDLVertexFormat(VertexFormat format) {
    switch (format) {
        case VertexFormat::Float2: return SDL_GPU_VERTEXELEMENTFORMAT_FLOAT2;
        case VertexFormat::Float3: return SDL_GPU_VERTEXELEMENTFORMAT_FLOAT3;
        case VertexFormat::Float4: return SDL_GPU_VERTEXELEMENTFORMAT_FLOAT4;
        default: return SDL_GPU_VERTEXELEMENTFORMAT_FLOAT3;
    }
}

Pipeline* RenderDevice::createGraphicsPipeline(Shader* vertexShader, Shader* fragmentShader,
                                               const GraphicsPipelineDesc& desc) {
    if (!m_device || !vertexShader || !fragmentShader ||
        !vertexShader->handle || !fragmentShader->handle) {
        return nullptr;
    }
    if (desc.numVertexBuffers > 0 &&
        (!desc.vertexBuffers || !desc.attributes || desc.numAttributes == 0)) {
        return nullptr;
    }
    // SDL_GPU's own limits. A layout past them fails: dropping the last attribute would draw with garbage in it.
    constexpr u32 kMaxVertexBuffers = 16;
    constexpr u32 kMaxVertexAttributes = 16;
    if (desc.numVertexBuffers > kMaxVertexBuffers || desc.numAttributes > kMaxVertexAttributes) {
        return nullptr;
    }

    SDL_GPUVertexBufferDescription sdlVertexBuffers[kMaxVertexBuffers]{};
    const u32 vbCount = desc.numVertexBuffers;
    for (u32 i = 0; i < vbCount; ++i) {
        sdlVertexBuffers[i].slot = desc.vertexBuffers[i].slot;
        sdlVertexBuffers[i].pitch = desc.vertexBuffers[i].stride;
        sdlVertexBuffers[i].input_rate = desc.vertexBuffers[i].perInstance
            ? SDL_GPU_VERTEXINPUTRATE_INSTANCE
            : SDL_GPU_VERTEXINPUTRATE_VERTEX;
        sdlVertexBuffers[i].instance_step_rate = 0;
    }

    SDL_GPUVertexAttribute sdlAttributes[kMaxVertexAttributes]{};
    const u32 attrCount = desc.numAttributes;
    for (u32 i = 0; i < attrCount; ++i) {
        sdlAttributes[i].location = desc.attributes[i].location;
        sdlAttributes[i].buffer_slot = desc.attributes[i].bufferSlot;
        sdlAttributes[i].format = toSDLVertexFormat(desc.attributes[i].format);
        sdlAttributes[i].offset = desc.attributes[i].offset;
    }

    SDL_GPUVertexInputState vertexInput{};
    vertexInput.vertex_buffer_descriptions = sdlVertexBuffers;
    vertexInput.num_vertex_buffers = vbCount;
    vertexInput.vertex_attributes = sdlAttributes;
    vertexInput.num_vertex_attributes = attrCount;

    SDL_GPURasterizerState rasterizer{};
    rasterizer.fill_mode = static_cast<SDL_GPUFillMode>(desc.fillMode);
    rasterizer.cull_mode = SDL_GPU_CULLMODE_NONE;
    rasterizer.front_face = SDL_GPU_FRONTFACE_COUNTER_CLOCKWISE;
    rasterizer.enable_depth_bias = false;
    rasterizer.enable_depth_clip = true;

    SDL_GPUMultisampleState multisample{};
    multisample.sample_count = SDL_GPU_SAMPLECOUNT_1;
    multisample.enable_mask = false;

    SDL_GPUDepthStencilState depthStencil{};
    depthStencil.enable_depth_test = desc.depthTest;
    depthStencil.enable_depth_write = desc.depthWrite;
    depthStencil.enable_stencil_test = false;
    depthStencil.compare_op = SDL_GPU_COMPAREOP_LESS_OR_EQUAL;

    const BlendMode blendMode =
        (desc.blendMode == BlendMode::None && desc.enableBlend) ? BlendMode::Alpha : desc.blendMode;
    SDL_GPUColorTargetBlendState blend{};
    blend.enable_blend = blendMode != BlendMode::None;
    blend.src_color_blendfactor = SDL_GPU_BLENDFACTOR_SRC_ALPHA;
    blend.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA;
    blend.color_blend_op = SDL_GPU_BLENDOP_ADD;
    blend.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
    blend.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE_MINUS_SRC_ALPHA;
    blend.alpha_blend_op = SDL_GPU_BLENDOP_ADD;
    if (blendMode == BlendMode::Premultiplied) {
        blend.src_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
    } else if (blendMode == BlendMode::Additive) {
        blend.src_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
    }
    if (blendMode == BlendMode::Min) {
        blend.src_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.dst_color_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.color_blend_op = SDL_GPU_BLENDOP_MIN;
        blend.src_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.dst_alpha_blendfactor = SDL_GPU_BLENDFACTOR_ONE;
        blend.alpha_blend_op = SDL_GPU_BLENDOP_MIN;
    }
    blend.color_write_mask = desc.colorWrite ? SDL_GPU_COLORCOMPONENT_R | SDL_GPU_COLORCOMPONENT_G |
                                                   SDL_GPU_COLORCOMPONENT_B | SDL_GPU_COLORCOMPONENT_A
                                             : 0;
    blend.enable_color_write_mask = true;

    SDL_GPUColorTargetDescription colorTargets[kMaxColorTargets]{};
    const u32 targetCount = desc.numColorTargets < 1 ? 1u
                          : (desc.numColorTargets > kMaxColorTargets ? kMaxColorTargets
                                                                     : desc.numColorTargets);
    colorTargets[0].format = static_cast<SDL_GPUTextureFormat>(desc.colorFormat);
    colorTargets[0].blend_state = blend;
    for (u32 i = 1; i < targetCount; ++i) {
        colorTargets[i].format =
            static_cast<SDL_GPUTextureFormat>(desc.extraColorFormats[i - 1]);
        // All MRT attachments share the blend state of the primary target.
        colorTargets[i].blend_state = blend;
    }

    SDL_GPUGraphicsPipelineTargetInfo targetInfo{};
    targetInfo.num_color_targets = targetCount;
    targetInfo.color_target_descriptions = colorTargets;
    targetInfo.has_depth_stencil_target = desc.depthTest || desc.depthWrite;
    targetInfo.depth_stencil_format = static_cast<SDL_GPUTextureFormat>(desc.depthFormat);

    SDL_GPUGraphicsPipelineCreateInfo pipelineInfo{};
    pipelineInfo.vertex_shader = vertexShader->handle;
    pipelineInfo.fragment_shader = fragmentShader->handle;
    pipelineInfo.vertex_input_state = vertexInput;
    pipelineInfo.primitive_type = SDL_GPU_PRIMITIVETYPE_TRIANGLELIST;
    pipelineInfo.rasterizer_state = rasterizer;
    pipelineInfo.multisample_state = multisample;
    pipelineInfo.depth_stencil_state = depthStencil;
    pipelineInfo.target_info = targetInfo;

    SDL_GPUGraphicsPipeline* gpuPipeline = SDL_CreateGPUGraphicsPipeline(m_device, &pipelineInfo);
    if (!gpuPipeline) {
        return nullptr;
    }

    auto* pipeline = new Pipeline();
    pipeline->handle = gpuPipeline;
    return pipeline;
}

ComputePipeline* RenderDevice::createComputePipeline(const ComputePipelineDesc& desc) {
    if (!m_device || !desc.code || desc.codeSize == 0) return nullptr;

    SDL_GPUComputePipelineCreateInfo info{};
    info.code = desc.code;
    info.code_size = desc.codeSize;
    info.entrypoint = desc.entryPoint ? desc.entryPoint : "main";
    switch (desc.format) {
        case ShaderBytecodeFormat::DXBC: info.format = SDL_GPU_SHADERFORMAT_DXBC; break;
        case ShaderBytecodeFormat::MSL: info.format = SDL_GPU_SHADERFORMAT_MSL; break;
        case ShaderBytecodeFormat::Metallib: info.format = SDL_GPU_SHADERFORMAT_METALLIB; break;
        case ShaderBytecodeFormat::SPIRV:
        default: info.format = SDL_GPU_SHADERFORMAT_SPIRV; break;
    }
    info.num_samplers = desc.numSamplers;
    info.num_readonly_storage_textures = desc.numReadonlyStorageTextures;
    info.num_readwrite_storage_textures = desc.numReadwriteStorageTextures;
    info.num_readonly_storage_buffers = desc.numReadonlyStorageBuffers;
    info.num_readwrite_storage_buffers = desc.numReadwriteStorageBuffers;
    info.num_uniform_buffers = desc.numUniformBuffers;
    info.threadcount_x = desc.threadCountX;
    info.threadcount_y = desc.threadCountY;
    info.threadcount_z = desc.threadCountZ;

    SDL_GPUComputePipeline* handle = SDL_CreateGPUComputePipeline(m_device, &info);
    if (!handle) return nullptr;
    auto* pipeline = new ComputePipeline();
    pipeline->handle = handle;
    return pipeline;
}

void RenderDevice::destroyComputePipeline(ComputePipeline* pipeline) {
    if (!pipeline) return;
    if (m_device && pipeline->handle) SDL_ReleaseGPUComputePipeline(m_device, pipeline->handle);
    delete pipeline;
}

Sampler* RenderDevice::createSampler(const SamplerDesc& desc) {
    if (!m_device) {
        return nullptr;
    }

    SDL_GPUSamplerCreateInfo samplerInfo{};
    samplerInfo.min_filter = desc.linearFilter ? SDL_GPU_FILTER_LINEAR : SDL_GPU_FILTER_NEAREST;
    samplerInfo.mag_filter = desc.linearFilter ? SDL_GPU_FILTER_LINEAR : SDL_GPU_FILTER_NEAREST;
    samplerInfo.mipmap_mode = desc.linearFilter
        ? SDL_GPU_SAMPLERMIPMAPMODE_LINEAR
        : SDL_GPU_SAMPLERMIPMAPMODE_NEAREST;
    samplerInfo.address_mode_u = desc.clampToEdge
        ? SDL_GPU_SAMPLERADDRESSMODE_CLAMP_TO_EDGE
        : SDL_GPU_SAMPLERADDRESSMODE_REPEAT;
    samplerInfo.address_mode_v = samplerInfo.address_mode_u;
    samplerInfo.address_mode_w = samplerInfo.address_mode_u;
    samplerInfo.mip_lod_bias = 0.0f;
    samplerInfo.min_lod = -1000.0f;
    samplerInfo.max_lod = 1000.0f;
    samplerInfo.enable_anisotropy = desc.linearFilter && desc.maxAnisotropy > 1.0f;
    samplerInfo.max_anisotropy = samplerInfo.enable_anisotropy
        ? (desc.maxAnisotropy > 16.0f ? 16.0f : desc.maxAnisotropy)
        : 1.0f;
    samplerInfo.enable_compare = false;

    SDL_GPUSampler* gpuSampler = SDL_CreateGPUSampler(m_device, &samplerInfo);
    if (!gpuSampler) {
        return nullptr;
    }

    auto* sampler = new Sampler();
    sampler->handle = gpuSampler;
    return sampler;
}

bool RenderDevice::uploadBuffer(Buffer* buffer, const void* data, u64 size, u64 offset) {
    if (!m_device || !buffer || !buffer->handle || !data || size == 0) {
        return false;
    }
    if (offset + size > buffer->size) {
        return false;
    }

    SDL_GPUTransferBufferCreateInfo transferInfo{};
    transferInfo.usage = SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD;
    transferInfo.size = static_cast<Uint32>(size);
    SDL_GPUTransferBuffer* transferBuffer = SDL_CreateGPUTransferBuffer(m_device, &transferInfo);
    if (!transferBuffer) {
        return false;
    }

    void* mapped = SDL_MapGPUTransferBuffer(m_device, transferBuffer, true);
    if (!mapped) {
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }
    std::memcpy(mapped, data, size);
    SDL_UnmapGPUTransferBuffer(m_device, transferBuffer);

    const bool useFrameCmd = m_activeFrameCmd && m_activeFrameCmd->nativeHandle() &&
                             !m_activeFrameCmd->isInRenderPass();
    SDL_GPUCommandBuffer* cmd =
        useFrameCmd ? m_activeFrameCmd->nativeHandle() : SDL_AcquireGPUCommandBuffer(m_device);
    if (!cmd) {
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }

    SDL_GPUCopyPass* copyPass = SDL_BeginGPUCopyPass(cmd);
    if (!copyPass) {
        if (!useFrameCmd) {
            SDL_SubmitGPUCommandBuffer(cmd);
        }
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }

    SDL_GPUTransferBufferLocation src{};
    src.transfer_buffer = transferBuffer;
    src.offset = 0;

    SDL_GPUBufferRegion dst{};
    dst.buffer = buffer->handle;
    dst.offset = static_cast<Uint32>(offset);
    dst.size = static_cast<Uint32>(size);

    SDL_UploadToGPUBuffer(copyPass, &src, &dst, false);
    SDL_EndGPUCopyPass(copyPass);

    if (useFrameCmd) {
        const u32 slot = m_frameIndex;
        if (m_pendingTransferCounts[slot] < 32) {
            m_pendingTransfers[slot][m_pendingTransferCounts[slot]++] = transferBuffer;
        } else {
            // Overflow: wait this frame so we can free the extra transfer.
            SDL_WaitForGPUIdle(m_device);
            SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        }
        return true;
    }

    SDL_SubmitGPUCommandBuffer(cmd);
    SDL_WaitForGPUIdle(m_device);
    SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
    return true;
}

bool RenderDevice::uploadTexture(Texture* texture, const void* pixels, u32 width, u32 height,
                                 u32 bytesPerPixel, u32 mipLevel) {
    return uploadTextureVolume(texture, pixels, width, height, 1, bytesPerPixel, mipLevel);
}

bool RenderDevice::uploadTexture3D(Texture* texture, const void* pixels, u32 width, u32 height,
                                   u32 depth, u32 bytesPerPixel, u32 mipLevel) {
    if (depth < 1) {
        return false;
    }
    return uploadTextureVolume(texture, pixels, width, height, depth, bytesPerPixel, mipLevel);
}

bool RenderDevice::uploadTextureLayer(Texture* texture, const void* pixels, u32 width, u32 height,
                                      u32 layer, u32 bytesPerPixel, u32 mipLevel) {
    if (!texture || texture->type != TextureType::Texture2DArray || layer >= texture->depth) {
        return false;
    }
    return uploadTextureVolume(texture, pixels, width, height, 1, bytesPerPixel, mipLevel, layer);
}

bool RenderDevice::uploadTextureRect(Texture* texture, const void* pixels, u32 x, u32 y, u32 width, u32 height,
                                     u32 bytesPerPixel, u32 mipLevel) {
    if (!texture || texture->type != TextureType::Texture2D || x + width > texture->width ||
        y + height > texture->height) {
        return false;
    }
    return uploadTextureVolume(texture, pixels, width, height, 1, bytesPerPixel, mipLevel, 0, x, y);
}

bool RenderDevice::uploadTextureVolume(Texture* texture, const void* pixels, u32 width,
                                       u32 height, u32 depth, u32 bytesPerPixel, u32 mipLevel,
                                       u32 layer, u32 x, u32 y) {
    if (!m_device || !texture || !texture->handle || !pixels || width < 1 || height < 1 ||
        depth < 1) {
        return false;
    }
    if (bytesPerPixel < 1 || bytesPerPixel > 16) {
        return false;
    }

    const u32 rowPitch = width * bytesPerPixel;
    const u64 slicePitch = static_cast<u64>(rowPitch) * static_cast<u64>(height);
    const u64 transferSize = slicePitch * static_cast<u64>(depth);

    SDL_GPUTransferBufferCreateInfo transferInfo{};
    transferInfo.usage = SDL_GPU_TRANSFERBUFFERUSAGE_UPLOAD;
    transferInfo.size = static_cast<Uint32>(transferSize);
    SDL_GPUTransferBuffer* transferBuffer = SDL_CreateGPUTransferBuffer(m_device, &transferInfo);
    if (!transferBuffer) {
        return false;
    }

    void* mapped = SDL_MapGPUTransferBuffer(m_device, transferBuffer, true);
    if (!mapped) {
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }
    std::memcpy(mapped, pixels, transferSize);
    SDL_UnmapGPUTransferBuffer(m_device, transferBuffer);

    const bool useFrameCmd = m_activeFrameCmd && m_activeFrameCmd->nativeHandle() &&
                             !m_activeFrameCmd->isInRenderPass();
    SDL_GPUCommandBuffer* cmd =
        useFrameCmd ? m_activeFrameCmd->nativeHandle() : SDL_AcquireGPUCommandBuffer(m_device);
    if (!cmd) {
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }

    SDL_GPUCopyPass* copyPass = SDL_BeginGPUCopyPass(cmd);
    if (!copyPass) {
        if (!useFrameCmd) {
            SDL_SubmitGPUCommandBuffer(cmd);
        }
        SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        return false;
    }

    SDL_GPUTextureTransferInfo src{};
    src.transfer_buffer = transferBuffer;
    src.offset = 0;
    src.pixels_per_row = width;
    src.rows_per_layer = height;

    SDL_GPUTextureRegion dst{};
    dst.texture = texture->handle;
    dst.mip_level = mipLevel;
    dst.layer = layer;
    dst.x = x;
    dst.y = y;
    dst.z = 0;
    dst.w = width;
    dst.h = height;
    dst.d = depth;

    SDL_UploadToGPUTexture(copyPass, &src, &dst, false);
    SDL_EndGPUCopyPass(copyPass);

    if (useFrameCmd) {
        const u32 slot = m_frameIndex;
        if (m_pendingTransferCounts[slot] < 32) {
            m_pendingTransfers[slot][m_pendingTransferCounts[slot]++] = transferBuffer;
        } else {
            SDL_WaitForGPUIdle(m_device);
            SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
        }
        return true;
    }

    SDL_SubmitGPUCommandBuffer(cmd);
    SDL_WaitForGPUIdle(m_device);
    SDL_ReleaseGPUTransferBuffer(m_device, transferBuffer);
    return true;
}

void RenderDevice::destroyPipeline(Pipeline* pipeline) {
    if (!pipeline) {
        return;
    }
    if (m_device && pipeline->handle) {
        SDL_ReleaseGPUGraphicsPipeline(m_device, pipeline->handle);
    }
    delete pipeline;
}

void RenderDevice::destroySampler(Sampler* sampler) {
    if (!sampler) {
        return;
    }
    if (m_device && sampler->handle) {
        SDL_ReleaseGPUSampler(m_device, sampler->handle);
    }
    delete sampler;
}

}  // namespace Caffeine::RHI
