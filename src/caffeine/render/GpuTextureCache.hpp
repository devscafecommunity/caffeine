#pragma once

#include "core/Types.hpp"

#ifdef CF_HAS_SDL3

#include "rhi/RenderDevice.hpp"

#include <future>
#include <string>
#include <unordered_map>
#include <utility>
#include <vector>

namespace Caffeine::Render {

/// Global GPU texture cache: path → RHI::Texture with refcount and mipmaps.
/// Decode happens once per path; render loop must only call acquire() (cache hit).
class GpuTextureCache {
public:
    static GpuTextureCache& instance();

    /// Returns a cached, fully mip-mapped 2D texture. Increments refcount.
    /// qualityTier: 0=full, 1=half, 2=quarter, 3=eighth resolution.
    /// `srgb` = colour data (albedo, emission) decoded to linear by the sampler; leave it off
    /// for normals, ORM and splat weights.
    /// A picture that is in memory at another tier comes back at that one while a thread decodes the tier asked for (unless the file is small):
    /// going near a tree must not stop the frame.
    RHI::Texture* acquire(RHI::RenderDevice* device, const std::string& path,
                          const std::string& projectRoot, u32 qualityTier = 0, bool srgb = false);

    /// Uploads pixel data under a stable cache key (embedded glTF images, etc.).
    RHI::Texture* acquireFromPixels(RHI::RenderDevice* device, const std::string& cacheKey,
                                    const u8* pixels, u32 width, u32 height, int channels,
                                    u32 qualityTier = 0, bool srgb = false);

    /// Decrement refcount for a resolved filesystem path.
    void release(RHI::RenderDevice* device, const std::string& resolvedPath);

    /// Decrement refcount by texture pointer (linear lookup).
    void release(RHI::RenderDevice* device, RHI::Texture* texture);

    RHI::Texture* whiteTexture(RHI::RenderDevice* device);

    /// One slice of a texture array: a picture (project path) multiplied by `tint`, or the flat colour `tint` when the
    /// path is empty or cannot be read.
    struct ArraySlice {
        std::string path;
        f32 tint[3] = {1.0f, 1.0f, 1.0f};
        /// An occlusion / roughness / metallic picture whose roughness replaces the blue channel (a relief slice: the
        /// shader works out the z of the normal from x and y).
        std::string roughnessPath;
    };
    /// A 2D array texture with one slice per entry, every picture resampled to `size` x `size` (bilinear) with a full
    /// box-filtered mip chain, so a layer of any resolution fits one array. The caller owns the texture
    /// (`device->destroyTexture`). Null when the device refuses it.
    RHI::Texture* buildTextureArray(RHI::RenderDevice* device, const std::vector<ArraySlice>& slices, u32 size,
                                    const std::string& projectRoot, bool srgb);
    /// A 1 x 1 x 1 white array: what a shader that samples an array reads when it has none.
    RHI::Texture* whiteTextureArray(RHI::RenderDevice* device);

    /// The mean colour of a picture (linear, from its sRGB texels), cached per file and reloaded when the
    /// file changes. Photon's voxels stand in a textured surface with it. False when the file is missing.
    bool averageColor(const std::string& path, const std::string& projectRoot, Vec3& out);

    /// Drop cache entry if file changed on disk (next acquire reloads).
    void invalidate(const std::string& resolvedPath);

    void releaseAll(RHI::RenderDevice* device);

    usize cachedEntryCount() const { return m_cache.size(); }

    /// True while a thread decodes a picture somebody asked for: a later frame will look sharper.
    bool loading();

private:
    struct Entry {
        RHI::Texture*       texture = nullptr;
        RHI::RenderDevice*  device  = nullptr;
        u32                 refCount = 0;
        u64                 fileStamp = 0;
        u32                 width = 0;
        u32                 height = 0;
    };

    std::string resolvePath(const std::string& path, const std::string& projectRoot) const;
    u64         fileTimestamp(const std::string& path) const;
    Entry*      findByTexture(RHI::Texture* texture);
    /// A decoded picture with its mip chain, ready to upload.
    struct Decoded {
        std::vector<std::vector<u8>> levels;
        u32 width = 0;
        u32 height = 0;
    };
    static Decoded decode(const std::string& resolved, u32 qualityTier);
    static RHI::Texture* upload(RHI::RenderDevice* device, const Decoded& picture, bool srgb);
    /// The same picture at another tier, for the meantime; null when there is none.
    Entry* otherTier(RHI::RenderDevice* device, const std::string& resolved, u32 qualityTier, bool srgb, u64 stamp);

    struct Job {
        u64 fileStamp = 0;
        u64 doneAtMs = 0;  ///< when it was first seen finished
        std::future<Decoded> picture;
    };
    std::unordered_map<std::string, Job> m_jobs;  ///< by cache key
    static constexpr usize kMaxJobs = 3;
    static constexpr u64 kSmallFile = 64 * 1024;  ///< decoded at once: not worth a thread
    static constexpr u64 kJobRecheckMs = 30;

    static void downscaleRgba(std::vector<u8>& rgba, u32& width, u32& height, u32 qualityTier);
    void        destroyEntry(RHI::RenderDevice* device, Entry& entry);

    struct Average {
        u64  fileStamp = 0;
        Vec3 colour{0.5f, 0.5f, 0.5f};
        bool valid = false;
    };
    std::unordered_map<std::string, Average> m_averages;
    std::unordered_map<std::string, Entry> m_cache;
    /// A draw asks for the same textures every frame. Resolving the path and reading the file's timestamp costs a
    /// few file-system calls, so a hit here (path, root, tier and colour space) returns the entry at once and the
    /// disk is looked at again only every kRecheckMs (a hot reload shows up that late). Cleared whenever an entry
    /// is dropped or invalidated, because it points into `m_cache`.
    struct Fast {
        Entry* entry = nullptr;
        u64    recheckAtMs = 0;
    };
    std::unordered_map<std::string, Fast> m_fast;
    static constexpr u64 kRecheckMs = 500;
    /// Textures replaced by an in-place file change while other systems still
    /// held the old pointer. Kept alive until their device shuts down.
    std::vector<std::pair<RHI::RenderDevice*, RHI::Texture*>> m_retired;
    RHI::Texture* m_white = nullptr;
    RHI::RenderDevice* m_whiteDevice = nullptr;
    RHI::Texture* m_whiteArray = nullptr;
    RHI::RenderDevice* m_whiteArrayDevice = nullptr;
};

}  // namespace Caffeine::Render

#endif
