#include "render/TerrainVegetationGpu.hpp"

#ifdef CF_HAS_SDL3

#include "render/ShaderBytecode.hpp"
#include "rhi/CommandBuffer.hpp"
#include "terrain/TerrainCache.hpp"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <unordered_map>

namespace Caffeine::Render {

TerrainVegetationGpu& TerrainVegetationGpu::instance() {
    static TerrainVegetationGpu gpu;
    return gpu;
}

Mat4 TerrainVegetationGpu::instanceMatrix(f32 x, f32 y, f32 z, const f32* up, f32 yaw, f32 scale) {
    // The heading is the yaw on the ground plane, pulled onto the plane the up axis stands on.
    Vec3 u(up[0], up[1], up[2]);
    Vec3 heading(std::cos(yaw), 0.0f, std::sin(yaw));
    const f32 along = heading.x * u.x + heading.y * u.y + heading.z * u.z;
    Vec3 forward(heading.x - u.x * along, heading.y - u.y * along, heading.z - u.z * along);
    f32 length = std::sqrt(forward.x * forward.x + forward.y * forward.y + forward.z * forward.z);
    if (length < 1e-5f) {
        forward = Vec3(1.0f, 0.0f, 0.0f);
        length = 1.0f;
    }
    forward = Vec3(forward.x / length, forward.y / length, forward.z / length);
    const Vec3 right(u.y * forward.z - u.z * forward.y, u.z * forward.x - u.x * forward.z, u.x * forward.y - u.y * forward.x);
    Mat4 m = Mat4::identity();
    // Columns: right (X), up (Y), forward (Z), position; scaled uniformly.
    m(0, 0) = right.x * scale;  m(1, 0) = right.y * scale;  m(2, 0) = right.z * scale;
    m(0, 1) = u.x * scale;      m(1, 1) = u.y * scale;      m(2, 1) = u.z * scale;
    m(0, 2) = forward.x * scale; m(1, 2) = forward.y * scale; m(2, 2) = forward.z * scale;
    m(0, 3) = x;  m(1, 3) = y;  m(2, 3) = z;
    return m;
}

void TerrainVegetationGpu::writeInstance(f32* out, const Mat4& model, const f32* tint) {
    std::memcpy(out, model.data(), 16 * sizeof(f32));
    // The last row of an affine matrix says nothing: it carries the colour, as what it adds to 1 (so zero is neutral).
    for (usize c = 0; c < 3; ++c) out[c * 4 + 3] = tint[c] - 1.0f;
}

void TerrainVegetationGpu::releaseChunk(RHI::RenderDevice* device, Entry& entry, Chunk& chunk) {
    ++m_changes;
    if (device) {
        for (VegetationBatch& batch : chunk.batches) {
            if (batch.buffer) device->destroyBuffer(batch.buffer);
        }
    }
    for (const Span& span : chunk.spans) {
        if (span.block >= entry.pool.size()) continue;
        std::vector<u8>& used = entry.pool[span.block].used;
        for (u32 i = 0; i < span.pages && span.firstPage + i < used.size(); ++i) used[span.firstPage + i] = 0;
    }
    chunk.batches.clear();
    chunk.runs.clear();
    chunk.spans.clear();
    chunk.built = false;
}

void TerrainVegetationGpu::releaseEntry(RHI::RenderDevice* device, Entry& entry) {
    for (auto& chunk : entry.chunks) releaseChunk(device, entry, chunk.second);
    entry.chunks.clear();
    if (device) {
        for (PoolBlock& block : entry.pool) {
            if (block.buffer) device->destroyBuffer(block.buffer);
        }
        for (const Frame& frame : entry.frames) {
            for (RHI::Buffer* b : {frame.pages, frame.groups, frame.args, frame.visible}) {
                if (b) device->destroyBuffer(b);
            }
        }
    }
    entry.pool.clear();
    for (Frame& frame : entry.frames) frame = Frame{};
}

u64 TerrainVegetationGpu::bytesFor(ECS::Entity entity) const {
    const auto it = m_entries.find(entity.id());
    if (it == m_entries.end()) return 0;
    u64 bytes = 0;
    for (const auto& chunk : it->second.chunks) {
        for (const VegetationBatch& batch : chunk.second.batches) bytes += static_cast<u64>(batch.count) * 16ull * sizeof(f32);
    }
    for (const PoolBlock& block : it->second.pool) {
        if (block.buffer) bytes += block.buffer->size;
    }
    for (const Frame& frame : it->second.frames) bytes += frame.pagesBytes + frame.groupsBytes + frame.argsBytes + frame.visibleBytes;
    return bytes;
}

void TerrainVegetationGpu::removeEntity(ECS::Entity entity, RHI::RenderDevice* device) {
    auto it = m_entries.find(entity.id());
    if (it == m_entries.end()) return;
    releaseEntry(device, it->second);
    m_entries.erase(it);
}

void TerrainVegetationGpu::releaseAll(RHI::RenderDevice* device) {
    for (auto& entry : m_entries) releaseEntry(device, entry.second);
    m_entries.clear();
    if (device && m_cullPipeline) device->destroyComputePipeline(m_cullPipeline);
    m_cullPipeline = nullptr;
    m_cullPipelineTried = false;
}

void TerrainVegetationGpu::collect(RHI::RenderDevice* device, ECS::Entity entity, const ECS::TerrainComponent& terrain,
                                   Terrain::TerrainCache& cache, const Mat4& world, const Vec3& cameraPos,
                                   const Spatial::Frustum& frustum, std::vector<VegetationBatch>& out, VegetationFrameStats* stats,
                                   u32 buildBudget) {
    using Terrain::TerrainVegetation;
    if (!device) return;
    const TerrainVegetation* veg = cache.vegetationFor(entity);
    Entry& entry = m_entries[entity.id()];

    // What changed since the last frame: whole terrain, some chunks, or the terrain moved.
    std::vector<u64> dirty;
    bool all = false;
    cache.takeVegetationDirty(entity, dirty, all);
    if (entry.hasWorld && std::memcmp(entry.world.data(), world.data(), sizeof(f32) * 16) != 0) all = true;
    entry.world = world;
    entry.hasWorld = true;
    if (all) {
        for (auto& chunk : entry.chunks) releaseChunk(device, entry, chunk.second);
        entry.chunks.clear();
    } else {
        for (u64 key : dirty) {
            auto it = entry.chunks.find(key);
            if (it == entry.chunks.end()) continue;
            releaseChunk(device, entry, it->second);
            entry.chunks.erase(it);
        }
    }
    if (!veg || veg->species().empty()) {
        for (auto& chunk : entry.chunks) releaseChunk(device, entry, chunk.second);
        entry.chunks.clear();
        return;
    }

    f32 farthest = 0.0f;
    for (const Terrain::VegetationSpecies& s : veg->species()) {
        if (s.visible && !s.meshes.empty()) farthest = std::max(farthest, s.maxDistance);
    }
    if (farthest <= 0.0f) return;

    const f32 halfX = terrain.worldSizeX * 0.5f, halfZ = terrain.worldSizeZ * 0.5f;
    const i32 x0 = TerrainVegetation::chunkOf(-halfX), x1 = TerrainVegetation::chunkOf(halfX);
    const i32 z0 = TerrainVegetation::chunkOf(-halfZ), z1 = TerrainVegetation::chunkOf(halfZ);
    const f32 chunk = TerrainVegetation::kChunkM;

    struct Wanted {
        i32 cx, cz;
        f32 distance;
    };
    std::vector<Wanted> waiting;
    for (i32 cz = z0; cz <= z1; ++cz) {
        for (i32 cx = x0; cx <= x1; ++cx) {
            // The chunk's box in world space (the ground and the tallest plant over it), by its eight corners.
            const f32 lx[2] = {static_cast<f32>(cx) * chunk, static_cast<f32>(cx + 1) * chunk};
            const f32 lz[2] = {static_cast<f32>(cz) * chunk, static_cast<f32>(cz + 1) * chunk};
            Spatial::AABB3D box;
            box.min = Vec3(1e30f, 1e30f, 1e30f);
            box.max = Vec3(-1e30f, -1e30f, -1e30f);
            for (int ix = 0; ix < 2; ++ix) {
                for (int iz = 0; iz < 2; ++iz) {
                    for (int iy = 0; iy < 2; ++iy) {
                        const Vec3 p = world.transformPoint(Vec3(lx[ix], iy ? terrain.maxHeight + 40.0f : -10.0f, lz[iz]));
                        box.min = Vec3(std::min(box.min.x, p.x), std::min(box.min.y, p.y), std::min(box.min.z, p.z));
                        box.max = Vec3(std::max(box.max.x, p.x), std::max(box.max.y, p.y), std::max(box.max.z, p.z));
                    }
                }
            }
            // The nearest point of the box: past the farthest species' reach nothing of it is drawn.
            const Vec3 nearest(std::clamp(cameraPos.x, box.min.x, box.max.x), std::clamp(cameraPos.y, box.min.y, box.max.y),
                               std::clamp(cameraPos.z, box.min.z, box.max.z));
            const f32 dx = nearest.x - cameraPos.x, dy = nearest.y - cameraPos.y, dz = nearest.z - cameraPos.z;
            const f32 distance = std::sqrt(dx * dx + dy * dy + dz * dz);
            if (distance > farthest) continue;
            if (!frustum.intersects(box)) continue;
            if (stats) ++stats->chunksVisible;
            const u64 key = TerrainVegetation::chunkKey(cx, cz);
            auto found = entry.chunks.find(key);
            if (found == entry.chunks.end() || !found->second.built) {
                waiting.push_back({cx, cz, distance});
                continue;
            }
            for (const VegetationBatch& batch : found->second.batches) {
                const Terrain::VegetationSpecies& s = veg->species()[batch.species];
                if (distance > s.maxDistance) continue;
                VegetationBatch visible = batch;
                visible.distance = distance;
                out.push_back(visible);
                if (stats) {
                    ++stats->batches;
                    stats->instances += batch.count;
                }
            }
        }
    }

    // Build the nearest waiting chunks, a few a frame.
    std::sort(waiting.begin(), waiting.end(), [](const Wanted& a, const Wanted& b) { return a.distance < b.distance; });
    const Terrain::VegetationField field = cache.vegetationField(entity, terrain);
    std::vector<Terrain::VegetationResolved> resolved;
    u32 built = 0;
    for (const Wanted& wanted : waiting) {
        if (built >= buildBudget) break;
        ++built;
        Chunk& made = entry.chunks[TerrainVegetation::chunkKey(wanted.cx, wanted.cz)];
        releaseChunk(device, entry, made);
        resolved.clear();
        veg->resolveChunk(wanted.cx, wanted.cz, field, resolved);
        usize i = 0;
        while (i < resolved.size()) {
            usize j = i;
            while (j < resolved.size() && resolved[j].species == resolved[i].species && resolved[j].variant == resolved[i].variant) ++j;
            const u32 count = static_cast<u32>(j - i);
            std::vector<f32> matrices;
            matrices.resize(static_cast<usize>(count) * 16);
            Mat4 first = Mat4::identity();
            Vec3 firstTint(1.0f, 1.0f, 1.0f);
            for (usize k = i; k < j; ++k) {
                const Terrain::VegetationResolved& r = resolved[k];
                const Mat4 model = world * instanceMatrix(r.x, r.y, r.z, r.up, r.yaw, r.scale);
                if (k == i) {
                    first = model;
                    firstTint = Vec3(r.tint[0], r.tint[1], r.tint[2]);
                }
                writeInstance(matrices.data() + (k - i) * 16, model, r.tint);
            }
            RHI::BufferDesc desc;
            desc.size = static_cast<u64>(matrices.size()) * sizeof(f32);
            desc.name = "TerrainVegetation";
            RHI::Buffer* buffer = device->createBuffer(desc, RHI::BufferUsage::Vertex);
            if (buffer && device->uploadBuffer(buffer, matrices.data(), desc.size)) {
                VegetationBatch batch;
                batch.buffer = buffer;
                batch.count = count;
                batch.species = resolved[i].species;
                batch.variant = resolved[i].variant;
                batch.first = first;
                batch.firstTint = firstTint;
                made.batches.push_back(batch);
            } else if (buffer) {
                device->destroyBuffer(buffer);
            }
            i = j;
        }
        made.built = true;
        if (stats) ++stats->chunksBuilt;
    }
    if (stats) stats->chunksWaiting += static_cast<u32>(waiting.size() > built ? waiting.size() - built : 0);
}


// ------------------------------------------------------------------------------------------------ GPU culling

namespace {

struct CullUBO {
    f32 planes[6][4];
    f32 camera[4];
    u32 params[4];  // y first page entry of the dispatch, z flags (1 frustum)
};

struct PageEntry {
    u32 page, count, group, pad;
};

}  // namespace

bool TerrainVegetationGpu::gpuCullSupported(RHI::RenderDevice* device) {
    if (!device) return false;
    const RHI::DeviceCapabilities caps = device->capabilities();
    return caps.indirectDraw && caps.computeStorageWrite && detectShaderFormat(device) == RHI::ShaderBytecodeFormat::SPIRV;
}

RHI::Buffer* TerrainVegetationGpu::ensureBuffer(RHI::RenderDevice* device, RHI::Buffer*& buffer, u64& capacity, u64 bytes,
                                                RHI::BufferUsage usage, const char* name) {
    if (buffer && capacity >= bytes) return buffer;
    if (buffer) device->destroyBuffer(buffer);
    buffer = nullptr;
    capacity = 0;
    // Grow by half again so a forest that fills in does not reallocate every frame.
    u64 wanted = std::max<u64>(bytes, 256);
    wanted += wanted / 2;
    RHI::BufferDesc desc;
    desc.size = wanted;
    desc.name = name;
    buffer = device->createBuffer(desc, usage);
    if (buffer) capacity = wanted;
    return buffer;
}

bool TerrainVegetationGpu::allocateSpan(RHI::RenderDevice* device, Entry& entry, u32 pages, Span& out) {
    if (pages == 0 || pages > kBlockPages) return false;
    // First fit in the blocks there are, then a new block.
    for (u32 b = 0; b <= entry.pool.size(); ++b) {
        if (b == entry.pool.size()) {
            PoolBlock block;
            RHI::BufferDesc desc;
            desc.size = static_cast<u64>(kBlockPages) * kPageInstances * 16ull * sizeof(f32);
            desc.name = "TerrainVegetationPool";
            block.buffer = device->createBuffer(desc, RHI::BufferUsage::StorageRead);
            if (!block.buffer) return false;
            block.used.assign(kBlockPages, 0);
            entry.pool.push_back(std::move(block));
        }
        std::vector<u8>& used = entry.pool[b].used;
        u32 run = 0;
        for (u32 i = 0; i < kBlockPages; ++i) {
            run = used[i] ? 0 : run + 1;
            if (run == pages) {
                out.block = b;
                out.firstPage = i + 1 - pages;
                out.pages = pages;
                for (u32 k = 0; k < pages; ++k) used[out.firstPage + k] = 1;
                return true;
            }
        }
    }
    return false;
}

bool TerrainVegetationGpu::collectGpu(RHI::RenderDevice* device, RHI::CommandBuffer* cmd, ECS::Entity entity,
                                      const ECS::TerrainComponent& terrain, Terrain::TerrainCache& cache, const Mat4& world,
                                      const Vec3& cameraPos, const std::array<Vec4, 6>& planes, const VegetationMeshLookup& lookup,
                                      VegetationGpuFrame& out, VegetationFrameStats* stats, u32 buildBudget, u32 slot,
                                      f32 distanceCap, f32 lodThreshold) {
    using Terrain::TerrainVegetation;
    if (!device || !cmd || slot >= kViewSlots || !gpuCullSupported(device)) return false;
    if (!m_cullPipelineTried) {
        m_cullPipelineTried = true;
        const RHI::ShaderBytecodeFormat format = detectShaderFormat(device);
        const ShaderBytecodeView bytecode = getBuiltinShaderBytecode(BuiltinShader::VegetationCull, format);
        if (bytecode.data && bytecode.size) {
            RHI::ComputePipelineDesc desc;
            desc.code = bytecode.data;
            desc.codeSize = bytecode.size;
            desc.entryPoint = bytecode.entryPoint;
            desc.format = format;
            desc.threadCountX = kPageInstances;
            desc.threadCountY = 1;
            desc.threadCountZ = 1;
            desc.numReadonlyStorageBuffers = 3;
            desc.numReadwriteStorageBuffers = 2;
            desc.numUniformBuffers = 1;
            m_cullPipeline = device->createComputePipeline(desc);
        }
    }
    if (!m_cullPipeline) return false;

    const TerrainVegetation* veg = cache.vegetationFor(entity);
    Entry& entry = m_entries[entity.id()];

    std::vector<u64> dirty;
    bool all = false;
    cache.takeVegetationDirty(entity, dirty, all);
    if (entry.hasWorld && std::memcmp(entry.world.data(), world.data(), sizeof(f32) * 16) != 0) all = true;
    entry.world = world;
    entry.hasWorld = true;
    if (all) {
        for (auto& chunk : entry.chunks) releaseChunk(device, entry, chunk.second);
        entry.chunks.clear();
    } else {
        for (u64 key : dirty) {
            auto it = entry.chunks.find(key);
            if (it == entry.chunks.end()) continue;
            releaseChunk(device, entry, it->second);
            entry.chunks.erase(it);
        }
    }
    if (!veg || veg->species().empty()) {
        for (auto& chunk : entry.chunks) releaseChunk(device, entry, chunk.second);
        entry.chunks.clear();
        return true;
    }

    f32 farthest = 0.0f;
    for (const Terrain::VegetationSpecies& sp : veg->species()) {
        if (sp.visible && !sp.meshes.empty()) farthest = std::max(farthest, std::min(sp.maxDistance, distanceCap));
    }
    if (farthest <= 0.0f) return true;

    // One species variant's visible instances across all chunks.
    struct Acc {
        u32 species = 0, variant = 0, total = 0;
        f32 distance = 1e30f;
        VegetationMeshInfo mesh;
        bool ok = false;
        u32 row = 0;
    };
    std::vector<Acc> accs;
    std::unordered_map<u32, u32> accOf;  // species * 256 + variant -> index in accs
    std::vector<std::vector<PageEntry>> entries(entry.pool.size());

    const f32 halfX = terrain.worldSizeX * 0.5f, halfZ = terrain.worldSizeZ * 0.5f;
    const i32 x0 = TerrainVegetation::chunkOf(-halfX), x1 = TerrainVegetation::chunkOf(halfX);
    const i32 z0 = TerrainVegetation::chunkOf(-halfZ), z1 = TerrainVegetation::chunkOf(halfZ);
    const f32 chunkM = TerrainVegetation::kChunkM;

    struct Wanted {
        i32 cx, cz;
        f32 distance;
    };
    std::vector<Wanted> waiting;
    for (i32 cz = z0; cz <= z1; ++cz) {
        for (i32 cx = x0; cx <= x1; ++cx) {
            const f32 lx[2] = {static_cast<f32>(cx) * chunkM, static_cast<f32>(cx + 1) * chunkM};
            const f32 lz[2] = {static_cast<f32>(cz) * chunkM, static_cast<f32>(cz + 1) * chunkM};
            Spatial::AABB3D box;
            box.min = Vec3(1e30f, 1e30f, 1e30f);
            box.max = Vec3(-1e30f, -1e30f, -1e30f);
            for (int ix = 0; ix < 2; ++ix) {
                for (int iz = 0; iz < 2; ++iz) {
                    for (int iy = 0; iy < 2; ++iy) {
                        const Vec3 p = world.transformPoint(Vec3(lx[ix], iy ? terrain.maxHeight + 40.0f : -10.0f, lz[iz]));
                        box.min = Vec3(std::min(box.min.x, p.x), std::min(box.min.y, p.y), std::min(box.min.z, p.z));
                        box.max = Vec3(std::max(box.max.x, p.x), std::max(box.max.y, p.y), std::max(box.max.z, p.z));
                    }
                }
            }
            const Vec3 nearest(std::clamp(cameraPos.x, box.min.x, box.max.x), std::clamp(cameraPos.y, box.min.y, box.max.y),
                               std::clamp(cameraPos.z, box.min.z, box.max.z));
            const f32 dx = nearest.x - cameraPos.x, dy = nearest.y - cameraPos.y, dz = nearest.z - cameraPos.z;
            const f32 distance = std::sqrt(dx * dx + dy * dy + dz * dz);
            if (distance > farthest) continue;
            bool outside = false;
            for (const Vec4& plane : planes) {
                // The box corner furthest along the plane's normal: if even that is behind the plane, the box is outside.
                const f32 px = plane.x >= 0.0f ? box.max.x : box.min.x;
                const f32 py = plane.y >= 0.0f ? box.max.y : box.min.y;
                const f32 pz = plane.z >= 0.0f ? box.max.z : box.min.z;
                if (plane.x * px + plane.y * py + plane.z * pz + plane.w < 0.0f) {
                    outside = true;
                    break;
                }
            }
            if (outside) continue;
            if (stats) ++stats->chunksVisible;
            const u64 key = TerrainVegetation::chunkKey(cx, cz);
            auto found = entry.chunks.find(key);
            if (found == entry.chunks.end() || !found->second.built) {
                if (buildBudget > 0) waiting.push_back({cx, cz, distance});
                continue;
            }
            for (const Run& run : found->second.runs) {
                const Terrain::VegetationSpecies& sp = veg->species()[run.species];
                if (!sp.visible || distance > std::min(sp.maxDistance, distanceCap)) continue;
                const u32 groupKey = run.species * 256u + run.variant;
                auto [slot, inserted] = accOf.try_emplace(groupKey, static_cast<u32>(accs.size()));
                if (inserted) {
                    Acc acc;
                    acc.species = run.species;
                    acc.variant = run.variant;
                    acc.ok = lookup && lookup(run.species, run.variant, acc.mesh) && acc.mesh.radius > 0.0f && !acc.mesh.lods.empty() &&
                             !acc.mesh.lods[0].slots.empty() && acc.mesh.lods.size() <= VegetationMeshInfo::kMaxLods;
                    accs.push_back(std::move(acc));
                }
                Acc& acc = accs[slot->second];
                if (!acc.ok) continue;
                acc.total += run.count;
                acc.distance = std::min(acc.distance, distance);
                if (entries.size() < entry.pool.size()) entries.resize(entry.pool.size());
                const u32 pages = (run.count + kPageInstances - 1) / kPageInstances;
                for (u32 p = 0; p < pages; ++p) {
                    PageEntry page;
                    page.page = run.firstPage + p;
                    page.count = std::min<u32>(kPageInstances, run.count - p * kPageInstances);
                    page.group = slot->second;
                    page.pad = 0;
                    entries[run.block].push_back(page);
                }
                if (stats) stats->instances += run.count;
            }
        }
    }

    // Build the nearest waiting chunks, a few a frame. A chunk's groups go into one span of pages, one upload.
    std::sort(waiting.begin(), waiting.end(), [](const Wanted& a, const Wanted& b) { return a.distance < b.distance; });
    const Terrain::VegetationField field = cache.vegetationField(entity, terrain);
    std::vector<Terrain::VegetationResolved> resolved;
    u32 built = 0;
    for (const Wanted& wanted : waiting) {
        if (built >= buildBudget) break;
        ++built;
        Chunk& made = entry.chunks[TerrainVegetation::chunkKey(wanted.cx, wanted.cz)];
        releaseChunk(device, entry, made);
        resolved.clear();
        veg->resolveChunk(wanted.cx, wanted.cz, field, resolved);

        // Pieces of at most 1024 pages, packed into spans of at most one block.
        struct Piece {
            u32 species, variant, count, firstStaged;  // firstStaged: page index in the staging area
        };
        std::vector<f32> staging;
        std::vector<Piece> pieces;
        u32 stagedPages = 0;
        auto flush = [&]() {
            if (stagedPages == 0) return;
            Span span;
            if (allocateSpan(device, entry, stagedPages, span) &&
                device->uploadBuffer(entry.pool[span.block].buffer, staging.data(), staging.size() * sizeof(f32),
                                     static_cast<u64>(span.firstPage) * kPageInstances * 16ull * sizeof(f32))) {
                made.spans.push_back(span);
                for (const Piece& piece : pieces) {
                    Run run;
                    run.species = piece.species;
                    run.variant = piece.variant;
                    run.count = piece.count;
                    run.block = span.block;
                    run.firstPage = span.firstPage + piece.firstStaged;
                    made.runs.push_back(run);
                }
            } else if (span.pages != 0 && span.block < entry.pool.size()) {
                // Allocated but not uploaded: give the pages back.
                for (u32 k = 0; k < span.pages; ++k) entry.pool[span.block].used[span.firstPage + k] = 0;
            }
            staging.clear();
            pieces.clear();
            stagedPages = 0;
        };
        constexpr u32 kPiecePages = 1024;
        usize i = 0;
        while (i < resolved.size()) {
            usize j = i;
            while (j < resolved.size() && resolved[j].species == resolved[i].species && resolved[j].variant == resolved[i].variant) ++j;
            usize k = i;
            while (k < j) {
                const u32 take = static_cast<u32>(std::min<usize>(j - k, static_cast<usize>(kPiecePages) * kPageInstances));
                const u32 pages = (take + kPageInstances - 1) / kPageInstances;
                if (stagedPages + pages > kBlockPages) flush();
                Piece piece{resolved[i].species, resolved[i].variant, take, stagedPages};
                const usize base = staging.size();
                staging.resize(base + static_cast<usize>(pages) * kPageInstances * 16, 0.0f);
                for (u32 n = 0; n < take; ++n) {
                    const Terrain::VegetationResolved& r = resolved[k + n];
                    const Mat4 model = world * instanceMatrix(r.x, r.y, r.z, r.up, r.yaw, r.scale);
                    writeInstance(staging.data() + base + static_cast<usize>(n) * 16, model, r.tint);
                }
                pieces.push_back(piece);
                stagedPages += pages;
                k += take;
            }
            i = j;
        }
        flush();
        made.built = true;
        if (stats) ++stats->chunksBuilt;
    }
    if (stats) stats->chunksWaiting += static_cast<u32>(waiting.size() > built ? waiting.size() - built : 0);

    // Lay out the groups: a row per species variant and level, a segment of the compacted list each (any level may take all the
    // variant's instances, so each gets room for them all), one indirect draw per slot.
    u32 totalInstances = 0, totalArgs = 0, totalRows = 0;
    for (Acc& acc : accs) {
        if (!acc.ok || acc.total == 0) {
            acc.ok = false;
            continue;
        }
        acc.row = totalRows;
        totalRows += static_cast<u32>(acc.mesh.lods.size());
    }
    if (totalRows == 0) return true;

    struct Row {
        f32 centre[3];
        f32 radius;
        f32 distance;
        u32 segment, argsFirst, argsCount;
        f32 errors[4];
        u32 lodCount;
    };
    std::vector<Row> rows(totalRows);
    std::vector<VegetationDrawGroup> groupList;
    for (usize g = 0; g < accs.size(); ++g) {
        Acc& acc = accs[g];
        if (!acc.ok) continue;
        const Terrain::VegetationSpecies& sp = veg->species()[acc.species];
        for (usize l = 0; l < acc.mesh.lods.size(); ++l) {
            Row& row = rows[acc.row + l];
            row.centre[0] = acc.mesh.centre.x;
            row.centre[1] = acc.mesh.centre.y;
            row.centre[2] = acc.mesh.centre.z;
            row.radius = acc.mesh.radius;
            row.distance = std::min(sp.maxDistance, distanceCap);
            row.segment = totalInstances;
            row.argsFirst = totalArgs;
            row.argsCount = static_cast<u32>(acc.mesh.lods[l].slots.size());
            for (int k = 0; k < 4; ++k) row.errors[k] = 0.0f;
            row.lodCount = 0;
            if (l == 0) {
                for (usize k = 0; k < acc.mesh.lods.size() && k < 4; ++k) row.errors[k] = acc.mesh.lods[k].error;
                row.lodCount = lodThreshold > 0.0f ? static_cast<u32>(std::min<usize>(acc.mesh.lods.size(), 4)) : 1u;
            }
            VegetationDrawGroup group;
            group.species = acc.species;
            group.variant = acc.variant;
            group.lod = static_cast<u32>(l);
            group.argsFirst = totalArgs;
            group.argsCount = row.argsCount;
            group.instances = acc.total;
            group.distance = acc.distance;
            groupList.push_back(group);
            totalArgs += row.argsCount;
            totalInstances += acc.total;
        }
    }
    std::vector<u32> args(static_cast<usize>(totalArgs) * 5, 0);
    for (usize g = 0; g < accs.size(); ++g) {
        const Acc& acc = accs[g];
        if (!acc.ok) continue;
        for (usize l = 0; l < acc.mesh.lods.size(); ++l) {
            const Row& row = rows[acc.row + l];
            for (usize slot = 0; slot < acc.mesh.lods[l].slots.size(); ++slot) {
                u32* a = args.data() + static_cast<usize>(row.argsFirst + slot) * 5;
                a[0] = acc.mesh.lods[l].slots[slot].indexCount;
                a[1] = 0;
                a[2] = acc.mesh.lods[l].slots[slot].firstIndex;
                a[3] = 0;
                a[4] = row.segment;
            }
        }
    }
    out.groups = std::move(groupList);
    if (stats) stats->batches += static_cast<u32>(out.groups.size());
    // The group table as floats: bit patterns for the integers.
    std::vector<f32> table(rows.size() * 16, 0.0f);
    for (usize r = 0; r < rows.size(); ++r) {
        f32* t = table.data() + r * 16;
        const Row& row = rows[r];
        t[0] = row.centre[0];
        t[1] = row.centre[1];
        t[2] = row.centre[2];
        t[3] = row.radius;
        t[4] = row.distance;
        const u32 bits[3] = {row.segment, row.argsFirst, row.argsCount};
        std::memcpy(t + 5, bits, sizeof(bits));
        for (int k = 0; k < 4; ++k) t[8 + k] = row.errors[k];
        std::memcpy(t + 12, &row.lodCount, sizeof(u32));
    }

    // All page entries, grouped by block; each names the first row of its variant.
    std::vector<PageEntry> flat;
    std::vector<std::pair<u32, u32>> perBlock(entries.size(), {0, 0});  // first entry, count
    for (usize b = 0; b < entries.size(); ++b) {
        perBlock[b].first = static_cast<u32>(flat.size());
        for (PageEntry page : entries[b]) {
            if (!accs[page.group].ok) continue;
            page.group = accs[page.group].row;
            flat.push_back(page);
        }
        perBlock[b].second = static_cast<u32>(flat.size()) - perBlock[b].first;
    }
    if (flat.empty()) {
        out.groups.clear();
        return true;
    }

    Frame& frame = entry.frames[slot];
    const u64 pagesBytes = flat.size() * sizeof(PageEntry);
    const u64 groupsBytes = table.size() * sizeof(f32);
    const u64 argsBytes = args.size() * sizeof(u32);
    const u64 visibleBytes = static_cast<u64>(totalInstances) * 16ull * sizeof(f32);
    if (!ensureBuffer(device, frame.pages, frame.pagesBytes, pagesBytes, RHI::BufferUsage::StorageRead, "TerrainVegetationPages") ||
        !ensureBuffer(device, frame.groups, frame.groupsBytes, groupsBytes, RHI::BufferUsage::StorageRead, "TerrainVegetationGroups") ||
        !ensureBuffer(device, frame.args, frame.argsBytes, argsBytes, RHI::BufferUsage::IndirectWrite, "TerrainVegetationArgs") ||
        !ensureBuffer(device, frame.visible, frame.visibleBytes, visibleBytes, RHI::BufferUsage::VertexWrite, "TerrainVegetationVisible")) {
        out.groups.clear();
        return false;
    }
    device->uploadBuffer(frame.pages, flat.data(), pagesBytes);
    device->uploadBuffer(frame.groups, table.data(), groupsBytes);
    device->uploadBuffer(frame.args, args.data(), argsBytes);
    if (slot == 0) {
        entry.lastArgs = args;
        entry.lastGroups = out.groups;
        entry.lastBefore = 0;
        for (const Acc& acc : accs) entry.lastBefore += acc.ok ? acc.total : 0;
    }

    CullUBO ubo{};
    for (int i = 0; i < 6; ++i) {
        ubo.planes[i][0] = planes[static_cast<usize>(i)].x;
        ubo.planes[i][1] = planes[static_cast<usize>(i)].y;
        ubo.planes[i][2] = planes[static_cast<usize>(i)].z;
        ubo.planes[i][3] = planes[static_cast<usize>(i)].w;
    }
    ubo.camera[0] = cameraPos.x;
    ubo.camera[1] = cameraPos.y;
    ubo.camera[2] = cameraPos.z;
    ubo.camera[3] = lodThreshold;
    ubo.params[2] = 1u;
    RHI::Buffer* rw[2] = {frame.args, frame.visible};
    cmd->beginComputePass(nullptr, 0, rw, 2);
    cmd->bindComputePipeline(m_cullPipeline);
    for (usize b = 0; b < perBlock.size(); ++b) {
        if (perBlock[b].second == 0) continue;
        RHI::Buffer* ro[3] = {entry.pool[b].buffer, frame.pages, frame.groups};
        cmd->bindComputeStorageBuffers(ro, 0, 3);
        ubo.params[1] = perBlock[b].first;
        cmd->pushComputeUniformData(0, &ubo, sizeof(ubo));
        cmd->dispatch(perBlock[b].second, 1, 1);
    }
    cmd->endComputePass();
    out.args = frame.args;
    out.visible = frame.visible;
    return true;
}

bool TerrainVegetationGpu::readStats(RHI::RenderDevice* device, ECS::Entity entity, VegetationGpuStats& out) {
    out = VegetationGpuStats{};
    const auto it = m_entries.find(entity.id());
    if (!device || it == m_entries.end() || it->second.lastArgs.empty() || !it->second.frames[0].args) return false;
    const Entry& entry = it->second;
    std::vector<u8> bytes;
    if (!device->readBuffer(entry.frames[0].args, bytes, entry.lastArgs.size() * sizeof(u32))) return false;
    if (bytes.size() < entry.lastArgs.size() * sizeof(u32)) return false;
    std::vector<u32> gpu(entry.lastArgs.size());
    std::memcpy(gpu.data(), bytes.data(), gpu.size() * sizeof(u32));
    out.groups = static_cast<u32>(entry.lastGroups.size());
    out.instancesBeforeCulling = entry.lastBefore;
    for (const VegetationDrawGroup& group : entry.lastGroups) {
        const u32 instances = gpu[static_cast<usize>(group.argsFirst) * 5 + 1];
        const usize level = std::min<usize>(group.lod, 3);
        out.instancesDrawn += instances;
        out.instancesByLevel[level] += instances;
        for (u32 slot = 0; slot < group.argsCount; ++slot) {
            const u64 triangles = static_cast<u64>(instances) * (entry.lastArgs[static_cast<usize>(group.argsFirst + slot) * 5] / 3);
            out.trianglesDrawn += triangles;
            out.trianglesByLevel[level] += triangles;
        }
    }
    return true;
}

}  // namespace Caffeine::Render
#endif
