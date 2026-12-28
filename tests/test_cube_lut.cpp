#include "catch.hpp"

#include "../src/caffeine/assets/CubeLut.hpp"
#include "../src/caffeine/assets/MeshCache.hpp"

#include <chrono>
#include <filesystem>
#include <fstream>
#include <string>

using namespace Caffeine;

TEST_CASE("A cube file is read with red fastest", "[assets][lut]") {
    std::string error;
    const std::string body = "0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1.5\n";
    const Assets::CubeLut lut =
        Assets::parseCubeLut("# a comment\nTITLE \"look\"\nLUT_3D_SIZE 2\r\nDOMAIN_MIN 0 0 0\n" + body, error);
    REQUIRE(lut.valid());
    CHECK(error.empty());
    CHECK(lut.colors[4] == 1.0f);
    CHECK(lut.colors[5] == 0.0f);
    CHECK(lut.colors[30] == 1.0f);  // clamped
}

TEST_CASE("A cube file that cannot be used says why", "[assets][lut]") {
    const char* const bad[] = {"", "LUT_1D_SIZE 2\n0 0 0\n1 1 1\n", "LUT_3D_SIZE 2\n0 0 0\n",
                               "LUT_3D_SIZE 9999\n", "LUT_3D_SIZE 2\nDOMAIN_MAX 2 2 2\n"};
    for (const char* text : bad) {
        std::string error;
        CHECK_FALSE(Assets::parseCubeLut(text, error).valid());
        CHECK_FALSE(error.empty());
    }
}

TEST_CASE("An asset is found by its path inside the Assets/Raw folder of an editor project", "[assets]") {
    namespace fs = std::filesystem;
    const fs::path root = fs::temp_directory_path() / "cf_assets_raw_project";
    fs::create_directories(root / "Assets" / "Raw" / "Looks");
    const fs::path file = root / "Assets" / "Raw" / "Looks" / "cf_only_here.cube";
    std::ofstream(file) << "x";
    const std::string found = Assets::MeshCache::resolveTexturePath("Looks/cf_only_here.cube", root.string());
    CHECK((!found.empty() && fs::equivalent(found, file)));
    fs::remove_all(root);
}

TEST_CASE("A mesh in memory is found without searching the disk, until it is removed", "[assets]") {
    namespace fs = std::filesystem;
    const fs::path root = fs::temp_directory_path() / "cf_mesh_lookup_project";
    fs::create_directories(root / "Assets" / "Raw");
    const fs::path file = root / "Assets" / "Raw" / "cf_lookup_only_here.obj";
    std::ofstream(file) << "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n";
    auto& cache = Assets::MeshCache::getInstance();
    const auto get = [&] { return cache.getMesh("cf_lookup_only_here.obj", root.string()); };
    Assets::Mesh3D* const mesh = get();
    REQUIRE(mesh);
    const std::string key = cache.getResolvedPath();
    CHECK(fs::equivalent(key, file));
    CHECK(cache.getMesh("cf_lookup_only_here.obj", (root / "elsewhere").string()) != mesh);

    // A frame of a forest asks some 500 times; searching the disk took about 0.4 ms each.
    const auto start = std::chrono::steady_clock::now();
    bool same = true;
    for (int i = 0; i < 20000; ++i) same = same && get() == mesh;
    CHECK(same);
    CHECK(std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count() < 1.0);
    CHECK(cache.getResolvedPath() == key);

    std::ofstream(file) << "v 0 0 0\nv 1 0 0\nv 0 1 0\nv 1 1 0\nf 1 2 3\nf 2 4 3\n";
    cache.remove(key);
    Assets::Mesh3D* const again = get();
    REQUIRE(again);
    CHECK(again->indices.size() == 6);
    cache.remove(key);
    fs::remove_all(root);
}
