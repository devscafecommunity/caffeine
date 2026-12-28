#include "render/VegetationLod.hpp"

#include "micromesh/Micromesh.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstring>
#include <future>
#include <map>
#include <unordered_map>

namespace Caffeine::Render {
namespace {

struct WeldKey {
    float v[8];
    bool operator==(const WeldKey& o) const { return std::memcmp(v, o.v, sizeof(v)) == 0; }
};
struct WeldHash {
    size_t operator()(const WeldKey& k) const {
        u64 h = 1469598103934665603ull;
        for (float f : k.v) {
            u32 bits;
            std::memcpy(&bits, &f, sizeof(bits));
            h = (h ^ bits) * 1099511628211ull;
        }
        return static_cast<size_t>(h);
    }
};

struct Cache {
    struct Entry {
        u32 revision = 0;
        u64 signature = 0;  ///< what the mesh was when built: its address may be reused by another mesh
        VegetationLods lods;
    };
    std::map<const Assets::Mesh3D*, Entry> entries;

    /// The mesh the thread works on. It has a copy: the mesh itself may go away meanwhile.
    struct Job {
        const Assets::Mesh3D* source = nullptr;
        u32 revision = 0;
        u64 signature = 0;
        std::future<VegetationLods> levels;
    };
    Job job;
    u64 finished = 0;
};

Cache& cache() {
    static Cache c;
    return c;
}

/// One sub-mesh welded (vertices that agree on position, normal and UV become one) and ready for the hierarchy.
struct Welded {
    std::vector<Vec3> positions, normals;
    std::vector<Vec2> uvs;
    std::vector<Vec4> tangents, colors;
    std::vector<u32> indices;
};

bool weld(const Assets::Mesh3D& mesh, u32 firstIndex, u32 indexCount, Welded& out) {
    const usize total = mesh.indices.size();
    if (firstIndex >= total || indexCount < 3) return false;
    const usize last = std::min<usize>(total, static_cast<usize>(firstIndex) + indexCount);
    const bool coloured = mesh.vertexColors.size() == mesh.vertices.size();
    std::unordered_map<WeldKey, u32, WeldHash> welded;
    for (usize k = firstIndex; k < last; ++k) {
        const u32 original = mesh.indices[k];
        if (original >= mesh.vertices.size()) return false;
        const Assets::Vertex3D& v = mesh.vertices[original];
        const WeldKey key{{v.position.x, v.position.y, v.position.z, v.normal.x, v.normal.y, v.normal.z, v.texcoord.x, v.texcoord.y}};
        const auto [it, inserted] = welded.emplace(key, static_cast<u32>(out.positions.size()));
        if (inserted) {
            out.positions.push_back(v.position);
            out.normals.push_back(v.normal);
            out.uvs.push_back(v.texcoord);
            out.tangents.push_back(v.tangent);
            out.colors.push_back(coloured ? mesh.vertexColors[original] : Vec4(1.0f, 1.0f, 1.0f, 1.0f));
        }
        out.indices.push_back(it->second);
    }
    return true;
}

/// A sub-mesh made of loose pieces (leaf cards, twigs, blades), in the order in which levels drop them from the end.
struct Pieces {
    std::vector<std::vector<u32>> indices;  ///< into the welded vertices
    f32 size = 0.0f;                        ///< median length of a piece; 0 = the sub-mesh is not made of pieces
};

constexpr usize kMinPieces = 40;
constexpr usize kMaxPieceTriangles = 32;

Pieces findPieces(const Welded& mesh) {
    // Vertices at one place belong together, whatever their normals and UVs.
    std::vector<u32> parent(mesh.positions.size());
    for (u32 i = 0; i < parent.size(); ++i) parent[i] = i;
    const auto root = [&](u32 i) {
        while (parent[i] != i) i = parent[i] = parent[parent[i]];
        return i;
    };
    std::unordered_map<WeldKey, u32, WeldHash> places;
    for (u32 i = 0; i < parent.size(); ++i) {
        const Vec3& p = mesh.positions[i];
        const auto [it, inserted] = places.emplace(WeldKey{{p.x, p.y, p.z, 0.0f, 0.0f, 0.0f, 0.0f, 0.0f}}, i);
        if (!inserted) parent[root(i)] = root(it->second);
    }
    for (usize t = 0; t + 2 < mesh.indices.size(); t += 3) {
        parent[root(mesh.indices[t])] = root(mesh.indices[t + 1]);
        parent[root(mesh.indices[t + 1])] = root(mesh.indices[t + 2]);
    }

    Pieces found;
    std::unordered_map<u32, u32> pieceOf;
    for (usize t = 0; t + 2 < mesh.indices.size(); t += 3) {
        const auto [it, inserted] = pieceOf.emplace(root(mesh.indices[t]), static_cast<u32>(found.indices.size()));
        if (inserted) found.indices.emplace_back();
        std::vector<u32>& piece = found.indices[it->second];
        piece.insert(piece.end(), mesh.indices.begin() + static_cast<std::ptrdiff_t>(t),
                     mesh.indices.begin() + static_cast<std::ptrdiff_t>(t + 3));
        if (piece.size() > kMaxPieceTriangles * 3) return {};
    }
    if (found.indices.size() < kMinPieces) return {};

    std::vector<f32> sizes;
    for (const std::vector<u32>& piece : found.indices) {
        Vec3 lo = mesh.positions[piece[0]], hi = lo;
        for (const u32 i : piece) {
            const Vec3& p = mesh.positions[i];
            lo = Vec3(std::min(lo.x, p.x), std::min(lo.y, p.y), std::min(lo.z, p.z));
            hi = Vec3(std::max(hi.x, p.x), std::max(hi.y, p.y), std::max(hi.z, p.z));
        }
        sizes.push_back((hi - lo).length());
    }
    std::nth_element(sizes.begin(), sizes.begin() + static_cast<std::ptrdiff_t>(sizes.size() / 2), sizes.end());
    found.size = sizes[sizes.size() / 2];

    // Shuffled, the same way every time: pieces come branch by branch, and dropping the last ones would bare a branch.
    u64 state = 0x9e3779b97f4a7c15ull;
    for (usize i = found.indices.size() - 1; i > 0; --i) {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        std::swap(found.indices[i], found.indices[state % (i + 1)]);
    }
    return found;
}

/// Appends `piece` to a level, larger by what the dropped ones leave uncovered: a long piece (a twig, a blade) only gets
/// wider, any other grows both ways.
void appendPiece(const Welded& from, const std::vector<u32>& piece, f32 share, bool coloured, Assets::Mesh3D& to) {
    Vec3 centre(0.0f, 0.0f, 0.0f);
    for (const u32 i : piece) centre = centre + from.positions[i];
    centre = centre / static_cast<f32>(piece.size());
    const auto farthest = [&](const Vec3& point) {
        u32 best = piece[0];
        for (const u32 i : piece) {
            if ((from.positions[i] - point).lengthSquared() > (from.positions[best] - point).lengthSquared()) best = i;
        }
        return from.positions[best];
    };
    const Vec3 tip = farthest(centre);
    const Vec3 span = farthest(tip) - tip;
    const f32 length = span.length();
    const Vec3 axis = length > 1e-6f ? span / length : Vec3(0.0f, 1.0f, 0.0f);
    f32 halfWidth = 0.0f;
    for (const u32 i : piece) {
        const Vec3 arm = from.positions[i] - centre;
        halfWidth = std::max(halfWidth, (arm - axis * arm.dot(axis)).length());
    }
    const bool longPiece = length > 6.0f * halfWidth;
    const f32 across = std::min(longPiece ? 1.0f / share : std::sqrt(1.0f / share), 3.0f);
    const f32 along = longPiece ? 1.0f : across;

    std::unordered_map<u32, u32> placed;
    for (const u32 i : piece) {
        const auto [it, inserted] = placed.emplace(i, static_cast<u32>(to.vertices.size()));
        if (inserted) {
            const Vec3 arm = from.positions[i] - centre;
            const Vec3 onAxis = axis * arm.dot(axis);
            Assets::Vertex3D vertex;
            vertex.position = centre + onAxis * along + (arm - onAxis) * across;
            vertex.normal = from.normals[i];
            vertex.texcoord = from.uvs[i];
            vertex.tangent = from.tangents[i];
            to.vertices.push_back(vertex);
            if (coloured) to.vertexColors.push_back(from.colors[i]);
        }
        to.indices.push_back(it->second);
    }
}

VegetationLods build(const Assets::Mesh3D& source, u32 maxLevels) {
    VegetationLods result;
    VegetationLodLevel base;
    base.triangles = static_cast<u32>(source.indices.size() / 3);
    result.levels.push_back(std::move(base));
    if (maxLevels < 2 || source.vertices.empty() || source.indices.size() < 3 * 24 || !source.skin.empty()) return result;

    // The sub-mesh ranges: one, or one per sub-mesh in order (the draws and the materials are per sub-mesh).
    struct Range {
        u32 first, count, material;
    };
    std::vector<Range> ranges;
    if (source.subMeshes.size() > 1) {
        for (const Assets::SubMesh& sub : source.subMeshes) ranges.push_back({sub.indexOffset, sub.indexCount, sub.materialIndex});
    } else {
        ranges.push_back({0, static_cast<u32>(source.indices.size()), source.subMeshes.empty() ? 0u : source.subMeshes[0].materialIndex});
    }
    std::vector<Welded> welded(ranges.size());
    std::vector<Micromesh::Data> hierarchies(ranges.size());
    std::vector<Pieces> pieces(ranges.size());
    f32 radius = 0.0f;
    {
        const Vec3 lo = source.bounds.min, hi = source.bounds.max;
        radius = (hi - lo).length() * 0.5f;
        if (radius <= 0.0f) {
            Vec3 a(1e30f, 1e30f, 1e30f), b(-1e30f, -1e30f, -1e30f);
            for (const Assets::Vertex3D& v : source.vertices) {
                a = Vec3(std::min(a.x, v.position.x), std::min(a.y, v.position.y), std::min(a.z, v.position.z));
                b = Vec3(std::max(b.x, v.position.x), std::max(b.y, v.position.y), std::max(b.z, v.position.z));
            }
            radius = (b - a).length() * 0.5f;
        }
    }
    if (radius <= 0.0f) return result;
    u32 levelCountMax = 0;
    f32 pieceSize = 0.0f;
    usize mostPieces = 0;
    for (usize r = 0; r < ranges.size(); ++r) {
        if (!weld(source, ranges[r].first, ranges[r].count, welded[r])) continue;
        pieces[r] = findPieces(welded[r]);
        if (pieces[r].size > 0.0f) {
            // The sub-mesh with the most triangles in pieces says how far away the thinning can start.
            if (welded[r].indices.size() > mostPieces) {
                mostPieces = welded[r].indices.size();
                pieceSize = pieces[r].size;
            }
            continue;
        }
        Micromesh::Attributes attributes;
        attributes.normals = &welded[r].normals;
        attributes.uvs = &welded[r].uvs;
        attributes.tangents = &welded[r].tangents;
        attributes.colors = &welded[r].colors;
        hierarchies[r] = Micromesh::build(welded[r].positions, welded[r].indices, attributes);
        levelCountMax = std::max(levelCountMax, hierarchies[r].levelCount);
    }
    if (levelCountMax < 2 && pieceSize <= 0.0f) return result;

    // Cut at growing fractions of the bounding radius; keep a cut only if it removes a good share of what the last kept one had.
    // A plant of pieces measures its levels in pieces: `share` of them stay.
    struct Cut {
        f32 threshold, share;
    };
    const Cut byRadius[] = {{0.015f * radius, 1.0f}, {0.05f * radius, 1.0f}, {0.12f * radius, 1.0f}};
    const Cut byPiece[] = {{0.06f * pieceSize, 0.6f}, {0.16f * pieceSize, 0.3f}, {0.4f * pieceSize, 0.12f}};
    u32 previous = result.levels[0].triangles;
    for (const Cut& level : pieceSize > 0.0f ? byPiece : byRadius) {
        if (result.levels.size() >= maxLevels) break;
        const f32 threshold = level.threshold;
        auto lod = std::make_unique<Assets::Mesh3D>(source);
        lod->vertexBuffer = nullptr;
        lod->indexBuffer = nullptr;
        lod->colorBuffer = nullptr;
        lod->gpuDeviceSerial = 0;
        lod->uploadedRevision = 0;
        lod->geometryRevision = 1;
        lod->skin.clear();
        lod->vertices.clear();
        lod->vertexColors.clear();
        lod->indices.clear();
        lod->subMeshes.clear();
        const bool coloured = source.vertexColors.size() == source.vertices.size();
        u32 triangles = 0;
        for (usize r = 0; r < ranges.size(); ++r) {
            const Micromesh::Data& data = hierarchies[r];
            Assets::SubMesh sub;
            if (source.subMeshes.size() > 1) sub = source.subMeshes[r];
            sub.materialIndex = ranges[r].material;
            sub.indexOffset = static_cast<u32>(lod->indices.size());
            const usize kept = static_cast<usize>(std::ceil(static_cast<f32>(pieces[r].indices.size()) * level.share));
            for (usize k = 0; k < kept; ++k) appendPiece(welded[r], pieces[r].indices[k], level.share, coloured, *lod);
            if (!data.clusters.empty()) {
                const u32 offset = static_cast<u32>(lod->vertices.size());
                for (usize v = 0; v < data.positions.size(); ++v) {
                    Assets::Vertex3D vertex;
                    vertex.position = data.positions[v];
                    vertex.normal = v < data.normals.size() ? data.normals[v] : Vec3(0.0f, 1.0f, 0.0f);
                    vertex.texcoord = v < data.uvs.size() ? data.uvs[v] : Vec2(0.0f, 0.0f);
                    vertex.tangent = v < data.tangents.size() ? data.tangents[v] : Vec4(1.0f, 0.0f, 0.0f, 1.0f);
                    lod->vertices.push_back(vertex);
                    if (coloured) lod->vertexColors.push_back(v < data.colors.size() ? data.colors[v] : Vec4(1.0f, 1.0f, 1.0f, 1.0f));
                }
                Micromesh::CutParams cut;
                cut.threshold = threshold;
                cut.viewDependent = false;
                std::vector<u32> cutIndices;
                for (const u32 cluster : Micromesh::selectCut(data, cut)) Micromesh::appendTriangles(data, cluster, cutIndices);
                for (const u32 index : cutIndices) lod->indices.push_back(offset + index);
            }
            sub.indexCount = static_cast<u32>(lod->indices.size()) - sub.indexOffset;
            triangles += sub.indexCount / 3;
            lod->subMeshes.push_back(sub);
        }
        if (triangles == 0 || triangles * 4 > previous * 3) continue;
        VegetationLodLevel made;
        made.mesh = std::move(lod);
        made.error = threshold;
        made.triangles = triangles;
        previous = triangles;
        result.levels.push_back(std::move(made));
    }
    return result;
}

}  // namespace

namespace {
u64 signatureOf(const Assets::Mesh3D& mesh) {
    u64 h = 1469598103934665603ull;
    auto mix = [&](u64 v) { h = (h ^ v) * 1099511628211ull; };
    mix(mesh.vertices.size());
    mix(mesh.indices.size());
    mix(mesh.subMeshes.size());
    const usize step = std::max<usize>(mesh.vertices.size() / 64, 1);
    for (usize i = 0; i < mesh.vertices.size(); i += step) {
        u32 bits[3];
        std::memcpy(bits, &mesh.vertices[i].position, sizeof(bits));
        mix(bits[0]);
        mix(bits[1]);
        mix(bits[2]);
    }
    return h;
}
}  // namespace

namespace {
const VegetationLods& onlyTheSource() {
    static const VegetationLods none = [] {
        VegetationLods n;
        n.levels.emplace_back();
        return n;
    }();
    return none;
}
}  // namespace

bool vegetationLodsLoading() {
    Cache& c = cache();
    if (!c.job.levels.valid()) return false;
    if (c.job.levels.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return true;
    Cache::Entry& entry = c.entries[c.job.source];
    entry.lods = c.job.levels.get();
    entry.revision = c.job.revision;
    entry.signature = c.job.signature;
    ++c.finished;
    return false;
}

const VegetationLods& vegetationLodsWhenReady(const Assets::Mesh3D* source, u32 maxLevels) {
    if (!source) return onlyTheSource();
    Cache& c = cache();
    vegetationLodsLoading();  // takes what is finished
    const u64 signature = signatureOf(*source);
    const auto known = c.entries.find(source);
    if (known != c.entries.end() && known->second.revision == source->geometryRevision && known->second.signature == signature &&
        !known->second.lods.levels.empty()) {
        return known->second.lods;
    }
    if (!c.job.levels.valid()) {
        c.job.source = source;
        c.job.revision = source->geometryRevision;
        c.job.signature = signature;
        c.job.levels = std::async(std::launch::async, [mesh = Assets::Mesh3D(*source), maxLevels] { return build(mesh, maxLevels); });
    }
    return onlyTheSource();
}

u64 vegetationLodsRevision() { return cache().finished; }

const VegetationLods& vegetationLods(const Assets::Mesh3D* source, u32 maxLevels) {
    if (!source) return onlyTheSource();
    Cache::Entry& entry = cache().entries[source];
    const u64 signature = signatureOf(*source);
    if (entry.revision == source->geometryRevision && entry.signature == signature && !entry.lods.levels.empty()) return entry.lods;
    entry.lods = build(*source, maxLevels);
    entry.revision = source->geometryRevision;
    entry.signature = signature;
    return entry.lods;
}

void clearVegetationLods() {
    if (cache().job.levels.valid()) cache().job.levels.get();
    cache().entries.clear();
}

std::vector<Assets::Mesh3D*> vegetationLodMeshes() {
    std::vector<Assets::Mesh3D*> meshes;
    for (auto& entry : cache().entries) {
        for (VegetationLodLevel& level : entry.second.lods.levels) {
            if (level.mesh) meshes.push_back(level.mesh.get());
        }
    }
    return meshes;
}

}  // namespace Caffeine::Render
