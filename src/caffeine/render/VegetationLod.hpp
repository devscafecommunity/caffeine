#pragma once

// Levels of detail for terrain vegetation: coarser copies of a species' mesh, cut from the mesh's Micromesh cluster hierarchy
// (the same quadric simplification with locked seams the Micromesh renderer uses), so a distant plant draws with a fraction of
// its triangles and keeps its UV seams, its hard edges and its sub-mesh materials. Built once per mesh and geometry revision.
//
// Leaves, twigs and blades of grass are loose pieces of a few triangles with no edge to collapse. A sub-mesh made of them is
// thinned instead: a level keeps a share of the pieces and makes them larger, so the crown covers as much as before.

#include "assets/MeshTypes.hpp"
#include "core/Types.hpp"

#include <memory>
#include <vector>

namespace Caffeine::Render {

struct VegetationLodLevel {
    /// The coarser mesh; null for level 0, which is the source mesh itself.
    std::unique_ptr<Assets::Mesh3D> mesh;
    /// Greatest error of the cut, in the mesh's own units. The GPU picks the coarsest level whose error, projected at the
    /// plant's distance, stays under a pixel budget.
    f32 error = 0.0f;
    u32 triangles = 0;
};

struct VegetationLods {
    std::vector<VegetationLodLevel> levels;  ///< levels[0] is the source; coarser ones follow, with growing error
};

/// The levels of `source`: the source plus up to `maxLevels - 1` coarser cuts, each at least a quarter smaller than the one
/// before. A mesh that does not simplify (too few triangles, nothing to collapse) has just level 0. Cached by mesh pointer and
/// geometry revision, so the first call for a mesh does the work (about a second for 80 000 triangles).
const VegetationLods& vegetationLods(const Assets::Mesh3D* source, u32 maxLevels = 4);

/// The same without waiting: a mesh seen for the first time has just level 0 while a thread builds the others, one mesh at a
/// time. Ask again every frame.
const VegetationLods& vegetationLodsWhenReady(const Assets::Mesh3D* source, u32 maxLevels = 4);

/// True while the thread builds levels.
bool vegetationLodsLoading();

/// Moves whenever levels built on the thread come into use.
u64 vegetationLodsRevision();

/// Forgets what was built (the meshes it holds are owned here; the renderer drops their GPU buffers first).
void clearVegetationLods();

/// The meshes the cache owns, so a renderer can release their GPU buffers.
std::vector<Assets::Mesh3D*> vegetationLodMeshes();

}  // namespace Caffeine::Render
