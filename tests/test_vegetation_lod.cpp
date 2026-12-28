#include "render/TerrainVegetationGpu.hpp"
#include "catch.hpp"

#include "../src/caffeine/render/VegetationLod.hpp"

#include <algorithm>
#include <chrono>
#include <cmath>
#include <set>
#include <thread>
#include <vector>

using namespace Caffeine;
using namespace Caffeine::Render;

namespace {

/// A UV sphere of radius 1 in two sub-meshes (the northern and the southern half), with UVs and a colour stream.
Assets::Mesh3D sphereInTwoSubMeshes(u32 rings, u32 segments) {
    Assets::Mesh3D mesh;
    const u32 stride = segments + 1;
    for (u32 r = 0; r <= rings; ++r) {
        const f32 v = static_cast<f32>(r) / static_cast<f32>(rings);
        const f32 phi = v * 3.14159265f;
        for (u32 s = 0; s <= segments; ++s) {
            const f32 u = static_cast<f32>(s) / static_cast<f32>(segments);
            const f32 theta = u * 6.2831853f;
            Assets::Vertex3D vertex;
            vertex.position = Vec3(std::sin(phi) * std::cos(theta), std::cos(phi), std::sin(phi) * std::sin(theta));
            vertex.normal = vertex.position;
            vertex.texcoord = Vec2(u, v);
            vertex.tangent = Vec4(1.0f, 0.0f, 0.0f, 1.0f);
            mesh.vertices.push_back(vertex);
            mesh.vertexColors.push_back(Vec4(1.0f, 0.5f, 0.25f, 1.0f));
        }
    }
    auto quads = [&](u32 r0, u32 r1, u32 material) {
        Assets::SubMesh sub;
        sub.indexOffset = static_cast<u32>(mesh.indices.size());
        sub.materialIndex = material;
        for (u32 r = r0; r < r1; ++r) {
            for (u32 s = 0; s < segments; ++s) {
                const u32 a = r * stride + s, b = a + 1, c = a + stride + 1, d = a + stride;
                for (u32 i : {a, c, b, a, d, c}) mesh.indices.push_back(i);
            }
        }
        sub.indexCount = static_cast<u32>(mesh.indices.size()) - sub.indexOffset;
        mesh.subMeshes.push_back(sub);
    };
    quads(0, rings / 2, 0);
    quads(rings / 2, rings, 1);
    mesh.materials.resize(2);
    mesh.bounds.min = Vec3(-1.0f, -1.0f, -1.0f);
    mesh.bounds.max = Vec3(1.0f, 1.0f, 1.0f);
    return mesh;
}

}  // namespace

TEST_CASE("vegetation levels of detail are coarser copies with the same sub-meshes", "[vegetation][lod]") {
    const Assets::Mesh3D source = sphereInTwoSubMeshes(32, 48);  // 3 072 triangles
    const VegetationLods& lods = vegetationLods(&source, 3);
    REQUIRE(lods.levels.size() >= 2);
    CHECK(lods.levels[0].mesh == nullptr);  // level 0 is the source itself
    CHECK(lods.levels[0].triangles == 3072);
    CHECK(lods.levels[0].error == 0.0f);

    u32 previous = lods.levels[0].triangles;
    f32 previousError = 0.0f;
    for (usize i = 1; i < lods.levels.size(); ++i) {
        const VegetationLodLevel& level = lods.levels[i];
        REQUIRE(level.mesh);
        // Each level is smaller and less exact than the last.
        CHECK(level.triangles * 4 <= previous * 3);
        CHECK(level.error > previousError);
        previous = level.triangles;
        previousError = level.error;
        // The sub-mesh structure and the materials stay: one draw and one material per sub-mesh, as in the source.
        REQUIRE(level.mesh->subMeshes.size() == 2);
        CHECK(level.mesh->subMeshes[0].materialIndex == 0);
        CHECK(level.mesh->subMeshes[1].materialIndex == 1);
        CHECK(level.mesh->materials.size() == source.materials.size());
        CHECK(level.mesh->subMeshes[0].indexOffset == 0);
        CHECK(level.mesh->subMeshes[1].indexOffset == level.mesh->subMeshes[0].indexCount);
        CHECK(level.mesh->subMeshes[0].indexCount + level.mesh->subMeshes[1].indexCount == level.mesh->indices.size());
        CHECK(level.mesh->indices.size() / 3 == level.triangles);
        CHECK(level.mesh->vertexColors.size() == level.mesh->vertices.size());
        // Nothing points outside the vertices, and the cut stays on the sphere's size.
        for (const u32 index : level.mesh->indices) REQUIRE(index < level.mesh->vertices.size());
        for (const Assets::Vertex3D& v : level.mesh->vertices) CHECK(v.position.length() <= 1.05f);
        CHECK(level.mesh->geometryRevision == 1);
        CHECK(level.mesh->vertexBuffer == nullptr);
    }
}

TEST_CASE("a mesh with nothing to simplify keeps one level, and the cache follows the mesh", "[vegetation][lod]") {
    Assets::Mesh3D cube;
    cube.vertices.resize(8);
    cube.indices = {0, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7};
    cube.bounds.min = Vec3(0, 0, 0);
    cube.bounds.max = Vec3(1, 1, 1);
    CHECK(vegetationLods(&cube).levels.size() == 1);
    CHECK(vegetationLods(nullptr).levels.size() == 1);

    // The same address, other geometry: the cache must not hand back the old levels.
    Assets::Mesh3D mesh = sphereInTwoSubMeshes(32, 48);
    const usize first = vegetationLods(&mesh, 3).levels.size();
    CHECK(first >= 2);
    mesh = sphereInTwoSubMeshes(4, 6);  // a coarse one now
    CHECK(vegetationLods(&mesh, 3).levels.size() == 1);
    mesh = sphereInTwoSubMeshes(32, 48);
    CHECK(vegetationLods(&mesh, 3).levels.size() == first);
    clearVegetationLods();
    CHECK(vegetationLodMeshes().empty());
}

TEST_CASE("levels built on the thread are the ones built at once", "[vegetation][lod]") {
    clearVegetationLods();
    const u64 before = vegetationLodsRevision();
    const Assets::Mesh3D mesh = sphereInTwoSubMeshes(32, 48);
    CHECK(vegetationLodsWhenReady(&mesh).levels.size() == 1);  // does not wait
    const auto start = std::chrono::steady_clock::now();
    while (vegetationLodsWhenReady(&mesh).levels.size() == 1 && std::chrono::steady_clock::now() - start < std::chrono::seconds(20)) {
        std::this_thread::sleep_for(std::chrono::milliseconds(2));
    }
    std::vector<u32> onThread, atOnce;
    for (const VegetationLodLevel& level : vegetationLodsWhenReady(&mesh).levels) onThread.push_back(level.triangles);
    CHECK(vegetationLodsRevision() == before + 1);
    clearVegetationLods();
    for (const VegetationLodLevel& level : vegetationLods(&mesh).levels) atOnce.push_back(level.triangles);
    CHECK(onThread.size() >= 2);
    CHECK(onThread == atOnce);
    clearVegetationLods();
}

TEST_CASE("A plant's colour travels in the unused row of its matrix", "[vegetation][render]") {
    const f32 up[3] = {0.0f, 1.0f, 0.0f};
    const Mat4 model = Render::TerrainVegetationGpu::instanceMatrix(3.0f, 4.0f, 5.0f, up, 0.7f, 2.0f);
    const f32 tint[3] = {0.5f, 1.0f, 0.75f};
    f32 data[16];
    Render::TerrainVegetationGpu::writeInstance(data, model, tint);
    CHECK(data[3] == -0.5f);
    CHECK(data[7] == 0.0f);
    CHECK(data[11] == -0.25f);
    for (usize i : {0u, 1u, 2u, 4u, 5u, 6u, 8u, 9u, 10u, 12u, 13u, 14u, 15u}) CHECK(data[i] == model.data()[i]);
}

TEST_CASE("a crown of loose leaves is thinned and keeps what it covers", "[vegetation][lod]") {
    // 400 square cards of 0.2 on a ball of radius 3, and 100 thin blades in a second sub-mesh.
    Assets::Mesh3D crown;
    const auto card = [&](const Vec3& at, f32 halfWidth, f32 halfHeight) {
        const u32 base = static_cast<u32>(crown.vertices.size());
        for (int k = 0; k < 4; ++k) {
            Assets::Vertex3D v;
            v.position = at + Vec3((k == 1 || k == 2) ? halfWidth : -halfWidth, k >= 2 ? halfHeight : -halfHeight, 0.0f);
            v.normal = Vec3(0.0f, 0.0f, 1.0f);
            v.texcoord = Vec2((k == 1 || k == 2) ? 1.0f : 0.0f, k >= 2 ? 1.0f : 0.0f);
            crown.vertices.push_back(v);
        }
        for (u32 i : {0u, 1u, 2u, 0u, 2u, 3u}) crown.indices.push_back(base + i);
    };
    const auto close = [&](u32 first) {
        Assets::SubMesh sub;
        sub.indexOffset = first;
        sub.indexCount = static_cast<u32>(crown.indices.size()) - first;
        sub.materialIndex = static_cast<u32>(crown.subMeshes.size());
        crown.subMeshes.push_back(sub);
    };
    const auto spot = [](int i) {
        const f32 y = 1.0f - 2.0f * (static_cast<f32>(i) + 0.5f) / 400.0f;
        const f32 turn = static_cast<f32>(i) * 2.399963f;
        return Vec3(std::cos(turn) * std::sqrt(1.0f - y * y), y, std::sin(turn) * std::sqrt(1.0f - y * y)) * 3.0f;
    };
    for (int i = 0; i < 400; ++i) card(spot(i), 0.1f, 0.1f);
    close(0);
    const u32 blades = static_cast<u32>(crown.indices.size());
    for (int i = 0; i < 100; ++i) card(spot(i * 4), 0.005f, 0.15f);
    close(blades);
    crown.materials.resize(2);
    crown.bounds.min = Vec3(-3.1f, -3.1f, -3.1f);
    crown.bounds.max = Vec3(3.1f, 3.1f, 3.1f);

    const auto area = [](const Assets::Mesh3D& mesh, const Assets::SubMesh& sub) {
        f32 sum = 0.0f;
        for (u32 k = sub.indexOffset; k < sub.indexOffset + sub.indexCount; k += 3) {
            const Vec3 a = mesh.vertices[mesh.indices[k]].position;
            sum += 0.5f * (mesh.vertices[mesh.indices[k + 1]].position - a).cross(mesh.vertices[mesh.indices[k + 2]].position - a).length();
        }
        return sum;
    };
    const VegetationLods& lods = vegetationLods(&crown);
    REQUIRE(lods.levels.size() == 4);
    CHECK(lods.levels[3].triangles < 150);  // of 1 000
    for (usize i = 1; i < lods.levels.size(); ++i) {
        const Assets::Mesh3D& level = *lods.levels[i].mesh;
        CHECK(lods.levels[i].error > lods.levels[i - 1].error);
        REQUIRE(level.subMeshes.size() == 2);
        CHECK(level.vertexColors.empty());
        const f32 leaves = area(level, level.subMeshes[0]) / area(crown, crown.subMeshes[0]);
        CHECK(leaves > 0.9f);
        CHECK(leaves < 1.1f);
        // A blade gets wider, not taller, and never more than three times.
        f32 tallest = 0.0f;
        const Assets::SubMesh& sub = level.subMeshes[1];
        for (u32 k = sub.indexOffset; k < sub.indexOffset + sub.indexCount; k += 3) {
            const f32 a = level.vertices[level.indices[k]].position.y, b = level.vertices[level.indices[k + 2]].position.y;
            tallest = std::max(tallest, std::abs(a - b));
        }
        CHECK(tallest < 0.33f);
        // All round the crown, not one side of it.
        Vec3 middle(0.0f, 0.0f, 0.0f);
        for (const Assets::Vertex3D& v : level.vertices) middle = middle + v.position;
        CHECK((middle / static_cast<f32>(level.vertices.size())).length() < 0.8f);
    }
    clearVegetationLods();
}
