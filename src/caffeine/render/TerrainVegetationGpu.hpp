#pragma once

// The GPU side of a terrain's vegetation (terrain editing roadmap, phase 3): one instance buffer per chunk and species
// variant, built on demand for what a camera can see, kept until an edit changes the chunk.
//
// Instances are never entities. A chunk of the terrain (32 m a side) is resolved on the CPU (`TerrainVegetation`), grouped
// by species and variant, and its model matrices go into one vertex buffer each; the renderer draws every buffer with one
// instanced call. Chunks are culled against the frustum and by distance, and only a few are built per frame, so a view that
// suddenly sees a forest fills in over a few frames instead of stalling.

#include "core/Types.hpp"
#include "ecs/Entity.hpp"
#include "ecs/TerrainComponents.hpp"
#include "math/Mat4.hpp"
#include "math/Vec3.hpp"
#include "spatial/Octree.hpp"

#include <array>
#include <functional>

#ifdef CF_HAS_SDL3
#include "rhi/RenderDevice.hpp"

#include <unordered_map>
#include <vector>

namespace Caffeine::Terrain {
class TerrainCache;
}

namespace Caffeine::Render {

/// One instanced draw: the instances of a species variant in one chunk.
struct VegetationBatch {
    RHI::Buffer* buffer = nullptr;
    u32 count = 0;
    u32 species = 0;  ///< palette index
    u32 variant = 0;
    Mat4 first = Mat4::identity();  ///< instance 0 in world space (a batch of one is drawn as a plain mesh)
    Vec3 firstTint{1.0f, 1.0f, 1.0f};  ///< the colour of the first plant (a batch of one is a plain draw)
    f32 distance = 0.0f;
};

/// What the GPU culling needs to know about the mesh of one species variant.
struct VegetationMeshInfo {
    struct Slot {
        u32 firstIndex = 0;
        u32 indexCount = 0;
    };
    struct Lod {
        f32 error = 0.0f;         ///< greatest error of this level in the mesh's own units (0 for the full mesh)
        std::vector<Slot> slots;  ///< one indexed draw per entry (a sub-mesh each), in sub-mesh order
    };
    Vec3 centre{0.0f, 0.0f, 0.0f};  ///< bounding sphere in the mesh's own space
    f32 radius = 0.0f;
    std::vector<Lod> lods;  ///< finest first, at most `kMaxLods`
    static constexpr u32 kMaxLods = 4;
};
using VegetationMeshLookup = std::function<bool(u32 species, u32 variant, VegetationMeshInfo&)>;

/// A species variant drawn by the GPU: its indirect draws (one per slot) read the compacted instance list.
struct VegetationDrawGroup {
    u32 species = 0;
    u32 variant = 0;
    u32 lod = 0;        ///< 0 is the full mesh
    u32 argsFirst = 0;  ///< first indirect draw of the group in `VegetationGpuFrame::args`
    u32 argsCount = 0;
    u32 instances = 0;  ///< capacity: the instances of the variant before culling (any level may take them all)
    f32 distance = 0.0f;
};

/// What a frame's GPU culling produced: draw `args` entry `argsFirst + slot` of every group with `visible` as the instance buffer.
struct VegetationGpuFrame {
    RHI::Buffer* args = nullptr;
    RHI::Buffer* visible = nullptr;
    std::vector<VegetationDrawGroup> groups;
};

/// What the GPU culling kept in the camera's last frame, read back from the draw arguments (a stall: for tests and a HUD, not per frame).
struct VegetationGpuStats {
    u32 groups = 0;                    ///< species variant and level draws
    u64 instancesDrawn = 0;
    u64 trianglesDrawn = 0;
    u64 instancesByLevel[4] = {0, 0, 0, 0};
    u64 trianglesByLevel[4] = {0, 0, 0, 0};
    u64 instancesBeforeCulling = 0;    ///< the plants of the chunks the camera could see
};

struct VegetationFrameStats {
    u32 chunksVisible = 0;
    u32 chunksBuilt = 0;      ///< built this frame
    u32 chunksWaiting = 0;    ///< visible but over the frame's build budget
    u32 batches = 0;
    u64 instances = 0;
};

class TerrainVegetationGpu {
public:
    static TerrainVegetationGpu& instance();

    /// Brings the entity's chunk buffers up to date and lists what to draw. At most `buildBudget` chunks are built.
    void collect(RHI::RenderDevice* device, ECS::Entity entity, const ECS::TerrainComponent& terrain, Terrain::TerrainCache& cache,
                 const Mat4& world, const Vec3& cameraPos, const Spatial::Frustum& frustum, std::vector<VegetationBatch>& out,
                 VegetationFrameStats* stats, u32 buildBudget = 6);

    /// True when the device can cull on the GPU: compute with storage buffers writing, indirect draws, SPIR-V.
    static bool gpuCullSupported(RHI::RenderDevice* device);

    /// GPU-driven version of `collect`: instances live in pages of a pool, a compute pass tests every plant against the frustum
    /// and its species' distance and compacts the survivors, and the draws take their counts from the GPU. `cmd` must not be
    /// inside a render pass. At most `buildBudget` chunks are built.
    ///
    /// A view is a camera or a shadow cascade: `planes` (inside is dot(n, p) + w >= 0) are what it sees, `slot` names the buffers
    /// its result lives in (`kViewSlots` of them: 0 is the camera, 1 and up the shadow cascades), `distanceCap` shortens the
    /// species' draw distance (shadows). `lodThreshold` is the error one pixel spans, in world units per metre of distance (0: always the full mesh). Chunks are only built for the camera (`buildBudget` > 0 in slot 0).
    bool collectGpu(RHI::RenderDevice* device, RHI::CommandBuffer* cmd, ECS::Entity entity, const ECS::TerrainComponent& terrain,
                    Terrain::TerrainCache& cache, const Mat4& world, const Vec3& cameraPos, const std::array<Vec4, 6>& planes,
                    const VegetationMeshLookup& lookup, VegetationGpuFrame& out, VegetationFrameStats* stats, u32 buildBudget = 6,
                    u32 slot = 0, f32 distanceCap = 1e30f, f32 lodThreshold = 0.0f);

    /// Reads back what the camera's last culling kept (waits for the GPU); false when nothing was culled yet.
    bool readStats(RHI::RenderDevice* device, ECS::Entity entity, VegetationGpuStats& out);

    /// Moves whenever a chunk of plants is built or dropped.
    u64 changes() const { return m_changes; }

    /// The GPU memory the entity's instance buffers take.
    u64 bytesFor(ECS::Entity entity) const;
    void removeEntity(ECS::Entity entity, RHI::RenderDevice* device);
    void releaseAll(RHI::RenderDevice* device);

    /// The matrix of an instance standing at (`x`, `y`, `z`) with this up axis, yaw (radians) and scale, in the terrain's space.
    static Mat4 instanceMatrix(f32 x, f32 y, f32 z, const f32* up, f32 yaw, f32 scale);
    /// Writes the 16 floats the instanced shaders read for a plant: its matrix, with its colour in the unused last row.
    static void writeInstance(f32* out, const Mat4& model, const f32* tint);

    /// Instances per page of the pool and pages per pool block (a block is one 16 MB storage buffer).
    static constexpr u32 kPageInstances = 64;
    static constexpr u32 kBlockPages = 4096;
    /// Camera plus the shadow cascades of one light.
    static constexpr u32 kViewSlots = 5;

private:
    u64 m_changes = 0;
    /// A species variant's instances of one chunk, contiguous in pages of a pool block.
    struct Run {
        u32 species = 0;
        u32 variant = 0;
        u32 count = 0;
        u32 block = 0;
        u32 firstPage = 0;
    };
    struct Span {
        u32 block = 0;
        u32 firstPage = 0;
        u32 pages = 0;
    };
    struct Chunk {
        std::vector<VegetationBatch> batches;
        std::vector<Run> runs;
        std::vector<Span> spans;
        bool built = false;
    };
    struct PoolBlock {
        RHI::Buffer* buffer = nullptr;
        std::vector<u8> used;  ///< one flag per page
    };
    struct Frame {
        RHI::Buffer* pages = nullptr;
        RHI::Buffer* groups = nullptr;
        RHI::Buffer* args = nullptr;
        RHI::Buffer* visible = nullptr;
        u64 pagesBytes = 0, groupsBytes = 0, argsBytes = 0, visibleBytes = 0;
    };
    struct Entry {
        std::unordered_map<u64, Chunk> chunks;
        std::vector<PoolBlock> pool;
        std::array<Frame, kViewSlots> frames;
        std::vector<u32> lastArgs;                  ///< the camera's arguments as uploaded (counts zero)
        std::vector<VegetationDrawGroup> lastGroups;
        u64 lastBefore = 0;
        Mat4 world = Mat4::identity();
        bool hasWorld = false;
    };
    void releaseChunk(RHI::RenderDevice* device, Entry& entry, Chunk& chunk);
    void releaseEntry(RHI::RenderDevice* device, Entry& entry);
    bool allocateSpan(RHI::RenderDevice* device, Entry& entry, u32 pages, Span& out);
    static RHI::Buffer* ensureBuffer(RHI::RenderDevice* device, RHI::Buffer*& buffer, u64& capacity, u64 bytes, RHI::BufferUsage usage,
                                     const char* name);

    RHI::ComputePipeline* m_cullPipeline = nullptr;
    bool m_cullPipelineTried = false;

    std::unordered_map<u32, Entry> m_entries;
};

}  // namespace Caffeine::Render
#endif
