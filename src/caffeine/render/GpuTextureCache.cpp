#include "render/GpuTextureCache.hpp"

#ifdef CF_HAS_SDL3

#include "assets/MeshCache.hpp"
#include "render/TextureQuality.hpp"

#include <stb/stb_image.h>

#include <algorithm>
#include <cmath>
#include "debug/Profiler.hpp"

#include <chrono>
#include <cstring>
#include <filesystem>
#include <vector>

namespace Caffeine::Render {
namespace {

void halveRgbaImage(const u8* src, u32 srcW, u32 srcH, std::vector<u8>& dst, u32& dstW, u32& dstH) {
    dstW = std::max(1u, srcW / 2);
    dstH = std::max(1u, srcH / 2);
    dst.resize(static_cast<size_t>(dstW) * static_cast<size_t>(dstH) * 4);
    for (u32 y = 0; y < dstH; ++y) {
        for (u32 x = 0; x < dstW; ++x) {
            const u32 sx = x * 2;
            const u32 sy = y * 2;
            u32 r = 0, g = 0, b = 0, a = 0;
            u32 count = 0;
            for (u32 oy = 0; oy < 2 && sy + oy < srcH; ++oy) {
                for (u32 ox = 0; ox < 2 && sx + ox < srcW; ++ox) {
                    const size_t idx =
                        (static_cast<size_t>(sy + oy) * static_cast<size_t>(srcW) +
                         static_cast<size_t>(sx + ox)) *
                        4;
                    r += src[idx + 0];
                    g += src[idx + 1];
                    b += src[idx + 2];
                    a += src[idx + 3];
                    ++count;
                }
            }
            if (count == 0) count = 1;
            const size_t out = (static_cast<size_t>(y) * static_cast<size_t>(dstW) +
                                static_cast<size_t>(x)) *
                               4;
            dst[out + 0] = static_cast<u8>(r / count);
            dst[out + 1] = static_cast<u8>(g / count);
            dst[out + 2] = static_cast<u8>(b / count);
            dst[out + 3] = static_cast<u8>(a / count);
        }
    }
}

/// The box-filtered mip chain of a picture, down to one texel, so minified textures don't shimmer.
std::vector<std::vector<u8>> mipChain(std::vector<u8> rgba, u32 width, u32 height) {
    std::vector<std::vector<u8>> levels;
    levels.push_back(std::move(rgba));
    while (std::max(width, height) > 1) {
        std::vector<u8> next;
        u32 nextW = 0;
        u32 nextH = 0;
        halveRgbaImage(levels.back().data(), width, height, next, nextW, nextH);
        levels.push_back(std::move(next));
        width = nextW;
        height = nextH;
    }
    return levels;
}

RHI::Texture* uploadLevels(RHI::RenderDevice* device, const std::vector<std::vector<u8>>& levels, u32 width, u32 height, bool srgb) {
    RHI::TextureDesc desc;
    desc.width = width;
    desc.height = height;
    desc.format = srgb ? RHI::TextureFormat::R8G8B8A8_UNORM_SRGB : RHI::TextureFormat::R8G8B8A8_UNORM;
    desc.usage = RHI::TextureUsage::Sampler;
    desc.mipLevels = static_cast<u32>(levels.size());
    RHI::Texture* texture = device->createTexture(desc);
    if (!texture) return nullptr;
    for (u32 level = 0; level < levels.size(); ++level) {
        if (!device->uploadTexture(texture, levels[level].data(), std::max(width >> level, 1u), std::max(height >> level, 1u), 4, level)) {
            device->destroyTexture(texture);
            return nullptr;
        }
    }
    return texture;
}

u64 steadyMs() {
    return static_cast<u64>(
        std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now().time_since_epoch()).count());
}

std::string colorSpaceKey(const std::string& key, bool srgb) {
    return srgb ? key + "#srgb" : key;
}

}  // namespace

GpuTextureCache& GpuTextureCache::instance() {
    static GpuTextureCache cache;
    return cache;
}

void GpuTextureCache::downscaleRgba(std::vector<u8>& rgba, u32& width, u32& height, u32 qualityTier) {
    for (u32 tier = 0; tier < qualityTier; ++tier) {
        if (width <= 16 && height <= 16) break;
        std::vector<u8> smaller;
        u32 newW = 0;
        u32 newH = 0;
        halveRgbaImage(rgba.data(), width, height, smaller, newW, newH);
        rgba = std::move(smaller);
        width = newW;
        height = newH;
    }
}

std::string GpuTextureCache::resolvePath(const std::string& path,
                                         const std::string& projectRoot) const {
    return Assets::MeshCache::resolveTexturePath(path, projectRoot);
}

u64 GpuTextureCache::fileTimestamp(const std::string& path) const {
    std::error_code ec;
    const auto ft = std::filesystem::last_write_time(path, ec);
    if (ec) return 0;
    return static_cast<u64>(ft.time_since_epoch().count());
}

GpuTextureCache::Entry* GpuTextureCache::findByTexture(RHI::Texture* texture) {
    if (!texture) return nullptr;
    for (auto& [_, entry] : m_cache) {
        if (entry.texture == texture) return &entry;
    }
    return nullptr;
}

void GpuTextureCache::destroyEntry(RHI::RenderDevice* device, Entry& entry) {
    if (device && entry.texture) {
        device->destroyTexture(entry.texture);
    }
    entry.texture = nullptr;
    entry.refCount = 0;
}

GpuTextureCache::Decoded GpuTextureCache::decode(const std::string& resolved, u32 qualityTier) {
    Decoded picture;
    int width = 0;
    int height = 0;
    int channels = 0;
    u8* pixels = stbi_load(resolved.c_str(), &width, &height, &channels, 4);
    if (!pixels || width < 1 || height < 1) {
        if (pixels) stbi_image_free(pixels);
        return picture;
    }
    picture.width = static_cast<u32>(width);
    picture.height = static_cast<u32>(height);
    std::vector<u8> rgba(pixels, pixels + static_cast<size_t>(width) * static_cast<size_t>(height) * 4);
    stbi_image_free(pixels);
    downscaleRgba(rgba, picture.width, picture.height, qualityTier);
    picture.levels = mipChain(std::move(rgba), picture.width, picture.height);
    return picture;
}

RHI::Texture* GpuTextureCache::upload(RHI::RenderDevice* device, const Decoded& picture, bool srgb) {
    return picture.levels.empty() ? nullptr : uploadLevels(device, picture.levels, picture.width, picture.height, srgb);
}

GpuTextureCache::Entry* GpuTextureCache::otherTier(RHI::RenderDevice* device, const std::string& resolved, u32 qualityTier, bool srgb,
                                                   u64 stamp) {
    // The nearest tier, the sharper one of two.
    for (i32 step = 1; step <= static_cast<i32>(kTextureQualityMaxTier); ++step) {
        for (const i32 tier : {static_cast<i32>(qualityTier) - step, static_cast<i32>(qualityTier) + step}) {
            if (tier < 0 || tier > static_cast<i32>(kTextureQualityMaxTier)) continue;
            const auto it = m_cache.find(colorSpaceKey(textureCacheKeyForTier(resolved, static_cast<u32>(tier)), srgb));
            if (it == m_cache.end() || !it->second.texture || it->second.device != device) continue;
            if (stamp != 0 && it->second.fileStamp == stamp) return &it->second;
        }
    }
    return nullptr;
}

bool GpuTextureCache::loading() {
    // A finished picture nobody came back for (the plant left the view) is not waited for.
    constexpr u64 kForgetMs = 1000;
    const u64 nowMs = steadyMs();
    for (auto it = m_jobs.begin(); it != m_jobs.end();) {
        Job& job = it->second;
        if (job.doneAtMs == 0 && job.picture.wait_for(std::chrono::seconds(0)) == std::future_status::ready) job.doneAtMs = nowMs;
        it = job.doneAtMs != 0 && nowMs > job.doneAtMs + kForgetMs ? m_jobs.erase(it) : std::next(it);
    }
    return !m_jobs.empty();
}

namespace {

// Bilinear resample of an RGBA picture to a square, multiplied by a tint (rgb only).
std::vector<u8> resampleSquare(const u8* src, u32 srcW, u32 srcH, u32 size, const f32* tint) {
    std::vector<u8> out(static_cast<size_t>(size) * size * 4);
    for (u32 y = 0; y < size; ++y) {
        const f32 fy = (static_cast<f32>(y) + 0.5f) * static_cast<f32>(srcH) / static_cast<f32>(size) - 0.5f;
        const i32 y0 = std::clamp<i32>(static_cast<i32>(std::floor(fy)), 0, static_cast<i32>(srcH) - 1);
        const i32 y1 = std::min<i32>(y0 + 1, static_cast<i32>(srcH) - 1);
        const f32 ty = std::clamp(fy - static_cast<f32>(y0), 0.0f, 1.0f);
        for (u32 x = 0; x < size; ++x) {
            const f32 fx = (static_cast<f32>(x) + 0.5f) * static_cast<f32>(srcW) / static_cast<f32>(size) - 0.5f;
            const i32 x0 = std::clamp<i32>(static_cast<i32>(std::floor(fx)), 0, static_cast<i32>(srcW) - 1);
            const i32 x1 = std::min<i32>(x0 + 1, static_cast<i32>(srcW) - 1);
            const f32 tx = std::clamp(fx - static_cast<f32>(x0), 0.0f, 1.0f);
            for (u32 c = 0; c < 4; ++c) {
                auto texel = [&](i32 px, i32 py) { return static_cast<f32>(src[(static_cast<size_t>(py) * srcW + px) * 4 + c]); };
                const f32 top = texel(x0, y0) + (texel(x1, y0) - texel(x0, y0)) * tx;
                const f32 bottom = texel(x0, y1) + (texel(x1, y1) - texel(x0, y1)) * tx;
                f32 value = top + (bottom - top) * ty;
                if (c < 3) value *= tint[c];
                out[(static_cast<size_t>(y) * size + x) * 4 + c] = static_cast<u8>(std::clamp(value, 0.0f, 255.0f) + 0.5f);
            }
        }
    }
    return out;
}

}  // namespace

RHI::Texture* GpuTextureCache::buildTextureArray(RHI::RenderDevice* device, const std::vector<ArraySlice>& slices, u32 size,
                                                 const std::string& projectRoot, bool srgb) {
    if (!device || slices.empty() || size < 4) return nullptr;
    u32 mipLevels = 1;
    for (u32 s = size; s > 1; s >>= 1) ++mipLevels;

    RHI::TextureDesc desc;
    desc.width = size;
    desc.height = size;
    desc.depth = static_cast<u32>(slices.size());
    desc.type = RHI::TextureType::Texture2DArray;
    desc.format = srgb ? RHI::TextureFormat::R8G8B8A8_UNORM_SRGB : RHI::TextureFormat::R8G8B8A8_UNORM;
    desc.usage = RHI::TextureUsage::Sampler;
    desc.mipLevels = mipLevels;
    RHI::Texture* texture = device->createTexture(desc);
    if (!texture) return nullptr;

    for (u32 layer = 0; layer < slices.size(); ++layer) {
        const ArraySlice& slice = slices[layer];
        std::vector<u8> rgba;
        const std::string resolved = slice.path.empty() ? std::string() : resolvePath(slice.path, projectRoot);
        int width = 0, height = 0, channels = 0;
        u8* pixels = resolved.empty() ? nullptr : stbi_load(resolved.c_str(), &width, &height, &channels, 4);
        if (pixels && width > 0 && height > 0) {
            rgba = resampleSquare(pixels, static_cast<u32>(width), static_cast<u32>(height), size, slice.tint);
        } else {
            // No picture: a flat colour from the tint (grey when the layer has none), so the layer is still visible.
            rgba.resize(static_cast<size_t>(size) * size * 4);
            for (size_t i = 0; i < rgba.size(); i += 4) {
                for (u32 c = 0; c < 3; ++c) rgba[i + c] = static_cast<u8>(std::clamp(slice.tint[c] * 128.0f, 0.0f, 255.0f));
                rgba[i + 3] = 255;
            }
        }
        if (pixels) stbi_image_free(pixels);

        if (!slice.roughnessPath.empty()) {
            const std::string file = resolvePath(slice.roughnessPath, projectRoot);
            int w = 0, h = 0, n = 0;
            if (u8* orm = stbi_load(file.c_str(), &w, &h, &n, 4)) {
                const f32 plain[3] = {1.0f, 1.0f, 1.0f};
                const std::vector<u8> scaled = resampleSquare(orm, static_cast<u32>(w), static_cast<u32>(h), size, plain);
                for (size_t i = 0; i < rgba.size(); i += 4) rgba[i + 2] = scaled[i + 1];
                stbi_image_free(orm);
            }
        }

        u32 levelW = size, levelH = size;
        for (u32 level = 0; level < mipLevels; ++level) {
            if (!device->uploadTextureLayer(texture, rgba.data(), levelW, levelH, layer, 4, level)) {
                device->destroyTexture(texture);
                return nullptr;
            }
            if (level + 1 == mipLevels) break;
            std::vector<u8> next;
            u32 nextW = 0, nextH = 0;
            halveRgbaImage(rgba.data(), levelW, levelH, next, nextW, nextH);
            rgba = std::move(next);
            levelW = nextW;
            levelH = nextH;
        }
    }
    return texture;
}

RHI::Texture* GpuTextureCache::whiteTextureArray(RHI::RenderDevice* device) {
    if (!device) return nullptr;
    if (m_whiteArray && m_whiteArrayDevice == device) return m_whiteArray;
    RHI::TextureDesc desc;
    desc.width = 1;
    desc.height = 1;
    desc.depth = 1;
    desc.type = RHI::TextureType::Texture2DArray;
    desc.usage = RHI::TextureUsage::Sampler;
    RHI::Texture* texture = device->createTexture(desc);
    if (!texture) return nullptr;
    const u8 white[4] = {255, 255, 255, 255};
    if (!device->uploadTextureLayer(texture, white, 1, 1, 0, 4, 0)) {
        device->destroyTexture(texture);
        return nullptr;
    }
    m_whiteArray = texture;
    m_whiteArrayDevice = device;
    return m_whiteArray;
}

bool GpuTextureCache::averageColor(const std::string& path, const std::string& projectRoot, Vec3& out) {
    if (path.empty()) return false;
    const std::string resolved = resolvePath(path, projectRoot);
    if (resolved.empty()) return false;
    const u64 stamp = fileTimestamp(resolved);
    auto it = m_averages.find(resolved);
    if (it != m_averages.end() && it->second.fileStamp == stamp) {
        out = it->second.colour;
        return it->second.valid;
    }
    Average entry;
    entry.fileStamp = stamp;
    int width = 0;
    int height = 0;
    int channels = 0;
    u8* pixels = stbi_load(resolved.c_str(), &width, &height, &channels, 4);
    if (pixels && width > 0 && height > 0) {
        // At most about 65k samples, evenly spread: a mean does not need every texel of a 4k picture.
        const size_t total = static_cast<size_t>(width) * static_cast<size_t>(height);
        const size_t stride = std::max<size_t>(1, total / 65536);
        double sum[3] = {0.0, 0.0, 0.0};
        double weight = 0.0;
        for (size_t i = 0; i < total; i += stride) {
            const u8* p = pixels + i * 4;
            const double a = p[3] / 255.0;
            for (int c = 0; c < 3; ++c) {
                const double v = p[c] / 255.0;
                const double linear = v <= 0.04045 ? v / 12.92 : std::pow((v + 0.055) / 1.055, 2.4);
                sum[c] += linear * a;
            }
            weight += a;
        }
        if (weight > 0.0) {
            entry.colour = Vec3(static_cast<f32>(sum[0] / weight), static_cast<f32>(sum[1] / weight),
                                static_cast<f32>(sum[2] / weight));
            entry.valid = true;
        }
    }
    if (pixels) stbi_image_free(pixels);
    m_averages[resolved] = entry;
    out = entry.colour;
    return entry.valid;
}

RHI::Texture* GpuTextureCache::acquireFromPixels(RHI::RenderDevice* device,
                                                 const std::string& cacheKey, const u8* pixels,
                                                 u32 width, u32 height, int channels,
                                                 u32 qualityTier, bool srgb) {
    if (!device || !pixels || width < 1 || height < 1 || cacheKey.empty()) return nullptr;

    const std::string tieredKey = colorSpaceKey(textureCacheKeyForTier(cacheKey, qualityTier), srgb);
    auto it = m_cache.find(tieredKey);
    if (it != m_cache.end() && it->second.texture) {
        it->second.refCount++;
        return it->second.texture;
    }

    const int srcChannels = channels > 0 ? channels : 4;
    const size_t pixelCount = static_cast<size_t>(width) * static_cast<size_t>(height);
    std::vector<u8> rgba(pixelCount * 4);
    if (srcChannels == 4) {
        std::memcpy(rgba.data(), pixels, pixelCount * 4);
    } else if (srcChannels == 3) {
        for (size_t i = 0; i < pixelCount; ++i) {
            rgba[i * 4 + 0] = pixels[i * 3 + 0];
            rgba[i * 4 + 1] = pixels[i * 3 + 1];
            rgba[i * 4 + 2] = pixels[i * 3 + 2];
            rgba[i * 4 + 3] = 255;
        }
    } else if (srcChannels == 1) {
        for (size_t i = 0; i < pixelCount; ++i) {
            const u8 v = pixels[i];
            rgba[i * 4 + 0] = v;
            rgba[i * 4 + 1] = v;
            rgba[i * 4 + 2] = v;
            rgba[i * 4 + 3] = 255;
        }
    } else {
        return nullptr;
    }

    u32 uploadW = width;
    u32 uploadH = height;
    downscaleRgba(rgba, uploadW, uploadH, qualityTier);

    RHI::Texture* texture = uploadLevels(device, mipChain(std::move(rgba), uploadW, uploadH), uploadW, uploadH, srgb);
    if (!texture) return nullptr;

    Entry entry;
    entry.texture = texture;
    entry.device = device;
    entry.refCount = 1;
    entry.width = uploadW;
    entry.height = uploadH;
    m_cache[tieredKey] = entry;
    return texture;
}

RHI::Texture* GpuTextureCache::acquire(RHI::RenderDevice* device, const std::string& path,
                                       const std::string& projectRoot, u32 qualityTier,
                                       bool srgb) {
    CF_PROFILE_SCOPE("texcache::acquire");
    if (!device || path.empty()) return nullptr;

    // The per-draw fast path: no file-system call while the entry was checked recently.
    static thread_local std::string fastKey;
    fastKey.assign(path);
    fastKey.push_back('\0');
    fastKey.append(projectRoot);
    fastKey.push_back('\0');
    fastKey.push_back(static_cast<char>('0' + std::min<u32>(qualityTier, 9u)));
    fastKey.push_back(srgb ? 's' : 'l');
    const u64 nowMs = steadyMs();
    if (auto fast = m_fast.find(fastKey); fast != m_fast.end()) {
        Entry* entry = fast->second.entry;
        if (nowMs < fast->second.recheckAtMs) {
            // A null entry is a remembered miss (a path that does not resolve or a picture that does not load):
            // asking the disk again every frame for a file that is not there costs about as much as a draw.
            if (!entry) return nullptr;
            if (entry->texture) {
                entry->refCount++;
                return entry->texture;
            }
        }
    }

    CF_PROFILE_SCOPE("texcache::slow");
    const std::string resolved = resolvePath(path, projectRoot);
    if (resolved.empty()) {
        m_fast[fastKey] = Fast{nullptr, nowMs + kRecheckMs};
        return nullptr;
    }

    const std::string cacheKey = colorSpaceKey(textureCacheKeyForTier(resolved, qualityTier), srgb);
    const u64 stamp = fileTimestamp(resolved);
    auto it = m_cache.find(cacheKey);
    if (it != m_cache.end() && it->second.texture) {
        Entry& entry = it->second;
        if (stamp != 0 && entry.fileStamp != stamp) {
            // Hot reload: a bake rewrote the same file. The scene renderer and
            // preview hold raw texture pointers across frames and do not
            // release them, so retire the old texture instead of destroying a
            // pointer that may still be bound by another system. The retired
            // list is drained on device shutdown.
            m_retired.emplace_back(entry.device, entry.texture);
            entry.texture = nullptr;
            entry.device = nullptr;
            entry.refCount = 0;
            entry.fileStamp = 0;
        } else {
            entry.refCount++;
            m_fast[fastKey] = Fast{&entry, nowMs + kRecheckMs};
            return entry.texture;
        }
    }

    RHI::Texture* texture = nullptr;
    std::error_code sizeError;
    const bool small = std::filesystem::file_size(resolved, sizeError) < kSmallFile;
    if (Entry* meantime = small ? nullptr : otherTier(device, resolved, qualityTier, srgb, stamp)) {
        const auto job = m_jobs.find(cacheKey);
        const bool done = job != m_jobs.end() && job->second.picture.wait_for(std::chrono::seconds(0)) == std::future_status::ready;
        if (!done) {
            if (job == m_jobs.end() && m_jobs.size() < kMaxJobs) {
                Job started;
                started.fileStamp = stamp;
                started.picture = std::async(std::launch::async, &GpuTextureCache::decode, resolved, qualityTier);
                m_jobs.emplace(cacheKey, std::move(started));
            }
            meantime->refCount++;
            m_fast[fastKey] = Fast{meantime, nowMs + kJobRecheckMs};
            return meantime->texture;
        }
        const Decoded picture = job->second.picture.get();
        if (job->second.fileStamp == stamp) texture = upload(device, picture, srgb);
        m_jobs.erase(job);
    }
    if (!texture) texture = upload(device, decode(resolved, qualityTier), srgb);
    if (!texture) {
        m_fast[fastKey] = Fast{nullptr, nowMs + kRecheckMs};
        return nullptr;
    }

    Entry entry;
    entry.texture = texture;
    entry.device = device;
    entry.refCount = 1;
    entry.fileStamp = stamp;
    entry.width = texture->width;
    entry.height = texture->height;
    m_cache[cacheKey] = entry;
    m_fast[fastKey] = Fast{&m_cache[cacheKey], nowMs + kRecheckMs};
    return texture;
}

void GpuTextureCache::release(RHI::RenderDevice* device, const std::string& resolvedPath) {
    if (resolvedPath.empty()) return;
    for (u32 tier = 0; tier <= kTextureQualityMaxTier; ++tier) {
        for (bool srgb : {false, true}) {
            const std::string key = colorSpaceKey(textureCacheKeyForTier(resolvedPath, tier), srgb);
            auto it = m_cache.find(key);
            if (it == m_cache.end()) continue;
            Entry& entry = it->second;
            if (entry.refCount > 0) entry.refCount--;
            if (entry.refCount == 0) {
                destroyEntry(device, entry);
                m_fast.clear();  // its entries point into m_cache
                m_cache.erase(it);
            }
        }
    }
}

void GpuTextureCache::release(RHI::RenderDevice* device, RHI::Texture* texture) {
    if (!texture || texture == m_white) return;
    Entry* entry = findByTexture(texture);
    if (!entry) return;
    for (auto it = m_cache.begin(); it != m_cache.end(); ++it) {
        if (&it->second == entry) {
            if (entry->refCount > 0) entry->refCount--;
            if (entry->refCount == 0) {
                destroyEntry(device, *entry);
                m_fast.clear();  // its entries point into m_cache
                m_cache.erase(it);
            }
            return;
        }
    }
}

RHI::Texture* GpuTextureCache::whiteTexture(RHI::RenderDevice* device) {
    if (m_white && m_whiteDevice == device) return m_white;
    if (!device) return nullptr;

    RHI::TextureDesc desc;
    desc.width = 1;
    desc.height = 1;
    desc.format = RHI::TextureFormat::R8G8B8A8_UNORM;
    desc.usage = RHI::TextureUsage::Sampler;
    desc.mipLevels = 1;
    m_white = device->createTexture(desc);
    if (!m_white) return nullptr;
    const u8 white[4] = {255, 255, 255, 255};
    device->uploadTexture(m_white, white, 1, 1, 4, 0);
    m_whiteDevice = device;
    return m_white;
}

void GpuTextureCache::invalidate(const std::string& resolvedPath) {
    m_fast.clear();
    for (u32 tier = 0; tier <= kTextureQualityMaxTier; ++tier) {
        for (bool srgb : {false, true}) {
            const std::string key = colorSpaceKey(textureCacheKeyForTier(resolvedPath, tier), srgb);
            auto it = m_cache.find(key);
            if (it != m_cache.end()) {
                it->second.fileStamp = 0;
            }
        }
    }
    auto it = m_cache.find(resolvedPath);
    if (it != m_cache.end()) {
        it->second.fileStamp = 0;
    }
}

void GpuTextureCache::releaseAll(RHI::RenderDevice* device) {
    m_fast.clear();
    m_jobs.clear();  // waits for the threads
    for (auto it = m_cache.begin(); it != m_cache.end();) {
        if (!device || it->second.device == device) {
            destroyEntry(device, it->second);
            it = m_cache.erase(it);
        } else {
            ++it;
        }
    }
    for (auto it = m_retired.begin(); it != m_retired.end();) {
        if (!device || it->first == device) {
            if (it->first && it->second) it->first->destroyTexture(it->second);
            it = m_retired.erase(it);
        } else {
            ++it;
        }
    }
    if (m_white && (!device || m_whiteDevice == device)) {
        if (device) device->destroyTexture(m_white);
        m_white = nullptr;
        m_whiteDevice = nullptr;
    }
    if (m_whiteArray && (!device || m_whiteArrayDevice == device)) {
        if (device) device->destroyTexture(m_whiteArray);
        m_whiteArray = nullptr;
        m_whiteArrayDevice = nullptr;
    }
}

}  // namespace Caffeine::Render

#endif
