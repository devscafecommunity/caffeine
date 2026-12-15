#include "render/VegetationLod.hpp"

#include "micromesh/Micromesh.hpp"

#include <algorithm>
#include <cstring>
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
    for (usize r = 0; r < ranges.size(); ++r) {
        if (!weld(source, ranges[r].first, ranges[r].count, welded[r])) continue;
        Micromesh::Attributes attributes;
        attributes.normals = &welded[r].normals;
        attributes.uvs = &welded[r].uvs;
        attributes.tangents = &welded[r].tangents;
        attributes.colors = &welded[r].colors;
        hierarchies[r] = Micromesh::build(welded[r].positions, welded[r].indices, attributes);
        levelCountMax = std::max(levelCountMax, hierarchies[r].levelCount);
    }
    if (levelCountMax < 2) return result;

    // Cut at growing fractions of the bounding radius; keep a cut only if it removes a good share of what the last kept one had.
    static const f32 kFractions[] = {0.015f, 0.05f, 0.12f};
    u32 previous = result.levels[0].triangles;
    for (const f32 fraction : kFractions) {
        if (result.levels.size() >= maxLevels) break;
        const f32 threshold = fraction * radius;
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
        VegetationLodLevel level;
        level.mesh = std::move(lod);
        level.error = threshold;
        level.triangles = triangles;
        previous = triangles;
        result.levels.push_back(std::move(level));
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

const VegetationLods& vegetationLods(const Assets::Mesh3D* source, u32 maxLevels) {
    static const VegetationLods none = [] {
        VegetationLods n;
        n.levels.emplace_back();
        return n;
    }();
    if (!source) return none;
    Cache::Entry& entry = cache().entries[source];
    const u64 signature = signatureOf(*source);
    if (entry.revision == source->geometryRevision && entry.signature == signature && !entry.lods.levels.empty()) return entry.lods;
    entry.lods = build(*source, maxLevels);
    entry.revision = source->geometryRevision;
    entry.signature = signature;
    return entry.lods;
}

void clearVegetationLods() { cache().entries.clear(); }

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
