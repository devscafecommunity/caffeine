//! Workspaces: the panels the dock opens for one kind of work.
//!
//! The dock used to open every panel at once, thirteen tabs in one strip and eleven in another, and the strips cut
//! their own titles off. A workspace opens only what one task needs; every other panel is still one entry of the View
//! menu or one search (`Ctrl+P`) away, and joins the dock where it belongs.
//!
//! All of them share a shape: the Hierarchy on the left, the work in the centre, its settings on the right, and Assets
//! next to the Console along the bottom. Each centre holds the Viewport and each right column the Inspector, which are
//! the two places a panel that is opened later is docked beside.

use super::*;
use crate::uikit::components::toggle_chip;

/// What a workspace opens, and how the window is shared out.
pub(super) struct Workspace {
    pub id: id::UiId,
    pub label: &'static str,
    /// The tabs of the centre pane, the first in front.
    pub centre: &'static [PaneKind],
    /// The tabs of the right column, the first in front.
    pub right: &'static [PaneKind],
    /// The share of the height above the bottom dock, of the width for the Hierarchy, and of the rest for the centre.
    pub split: (f32, f32, f32),
}

/// The split of a workspace that edits the scene (the right column fits its four tabs in a 1600 px window), and of
/// one whose centre is a node graph (wider, with less Hierarchy).
const SCENE_SPLIT: (f32, f32, f32) = (0.66, 0.16, 0.69);
const GRAPH_SPLIT: (f32, f32, f32) = (0.72, 0.13, 0.78);
/// The split of the Terrain workspace: its right column holds four tools side by side.
const TOOLS_SPLIT: (f32, f32, f32) = (0.66, 0.14, 0.65);

impl LayoutPreset {
    /// The workspaces, in the order of the top bar and of `Ctrl+1` to `Ctrl+6`.
    pub(super) const WORKSPACES: [LayoutPreset; 6] = [
        LayoutPreset::Default,
        LayoutPreset::Terrain,
        LayoutPreset::Nature,
        LayoutPreset::Materials,
        LayoutPreset::World,
        LayoutPreset::Code,
    ];

    pub(super) fn workspace(self) -> Workspace {
        use PaneKind::*;
        match self {
            LayoutPreset::Default => Workspace {
                id: id::WORKSPACE_SCENE,
                label: "Scene",
                centre: &[Viewport, Gameplay, CameraPreview],
                right: &[Inspector, Environment, Photon, Grading],
                split: SCENE_SPLIT,
            },
            // The Scene workspace with most of the window for the picture.
            LayoutPreset::Viewport => Workspace {
                split: (0.80, 0.14, 0.83),
                ..LayoutPreset::Default.workspace()
            },
            LayoutPreset::Terrain => Workspace {
                id: id::WORKSPACE_TERRAIN,
                label: "Terrain",
                centre: &[Viewport, TerrainGenerator],
                right: &[
                    TerrainBrush,
                    TerrainPaint,
                    TerrainVegetation,
                    TerrainPath,
                    Inspector,
                ],
                split: TOOLS_SPLIT,
            },
            LayoutPreset::Nature => Workspace {
                id: id::WORKSPACE_NATURE,
                label: "Nature",
                centre: &[NatureGenerator, Viewport],
                right: &[TerrainVegetation, Inspector],
                split: GRAPH_SPLIT,
            },
            LayoutPreset::Materials => Workspace {
                id: id::WORKSPACE_MATERIALS,
                label: "Materials",
                centre: &[Viewport, Generator, TextureGenerator, TextureSet],
                right: &[Material, Inspector],
                split: SCENE_SPLIT,
            },
            LayoutPreset::World => Workspace {
                id: id::WORKSPACE_WORLD,
                label: "World",
                centre: &[World, Viewport, WaterGenerator],
                right: &[Inspector, Environment],
                split: GRAPH_SPLIT,
            },
            LayoutPreset::Code => Workspace {
                id: id::WORKSPACE_CODE,
                label: "Code",
                centre: &[Script, DryadNodes, Viewport],
                right: &[Inspector],
                split: GRAPH_SPLIT,
            },
        }
    }
}

impl PaneKind {
    /// The panel a tab that is opened later is docked beside: the Inspector for what is set while looking at the
    /// scene, the Viewport for everything that needs room.
    fn docks_beside(self) -> PaneKind {
        use PaneKind::*;
        match self {
            Inspector | Material | Profiler | Performance | Grading | Photon | Environment
            | Audio | TerrainBrush | TerrainPaint | TerrainVegetation | TerrainPath
            | PhaseShift | Rig2d => Inspector,
            Assets | Console => Assets,
            Hierarchy => Hierarchy,
            _ => Viewport,
        }
    }
}

impl App {
    pub(super) fn layout_configuration(
        preset: LayoutPreset,
    ) -> pane_grid::Configuration<PaneGroup> {
        use pane_grid::{Axis, Configuration};
        let workspace = preset.workspace();
        let (top, left, centre) = workspace.split;
        let pane = |pages: &[PaneKind]| Box::new(Configuration::Pane(PaneGroup::new(pages)));
        Configuration::Split {
            axis: Axis::Horizontal,
            ratio: top,
            a: Box::new(Configuration::Split {
                axis: Axis::Vertical,
                ratio: left,
                a: pane(&[PaneKind::Hierarchy]),
                b: Box::new(Configuration::Split {
                    axis: Axis::Vertical,
                    ratio: centre,
                    a: pane(workspace.centre),
                    b: pane(workspace.right),
                }),
            }),
            b: pane(&[PaneKind::Assets, PaneKind::Console]),
        }
    }

    /// Opens a workspace: its panels replace what the dock held, and the ones in front are made ready as if their
    /// View menu entry had been used.
    pub(super) fn open_workspace(&mut self, preset: LayoutPreset) {
        self.panes = pane_grid::State::with_configuration(Self::layout_configuration(preset));
        self.workspace = preset;
        self.viewport_hovered = false;
        self.fly_keys.clear();
        let workspace = preset.workspace();
        for front in [workspace.centre[0], workspace.right[0]] {
            self.go_to_pane(front);
        }
    }

    /// Brings a tab to the front of its pane, docking it first when no pane holds it. True when it was already there.
    pub(super) fn reveal_page(&mut self, kind: PaneKind) -> bool {
        self.panes.restore();
        let mut found = false;
        for (_, group) in self.panes.iter_mut() {
            if let Some(index) = group.pages.iter().position(|page| *page == kind) {
                group.active = index;
                found = true;
            }
        }
        if found {
            return true;
        }
        // Beside the panel it belongs with, or in the widest pane when the user closed that one.
        let beside = kind.docks_beside();
        let home = self
            .panes
            .iter()
            .find(|(_, group)| group.pages.contains(&beside))
            .or_else(|| self.panes.iter().max_by_key(|(_, group)| group.pages.len()))
            .map(|(pane, _)| *pane);
        if let Some(group) = home.and_then(|pane| self.panes.get_mut(pane)) {
            group.pages.push(kind);
            group.active = group.pages.len() - 1;
        }
        false
    }

    /// The workspace buttons of the top bar: the one in use is lit.
    pub(super) fn workspace_bar(&self) -> Element<'_, Message> {
        toolbar::group(
            LayoutPreset::WORKSPACES
                .into_iter()
                .map(|preset| {
                    let workspace = preset.workspace();
                    toggle_chip::view(
                        workspace.id,
                        workspace.label,
                        self.workspace.workspace().label == workspace.label,
                        theme::ACCENT,
                        Message::Layout(preset),
                    )
                })
                .collect(),
        )
    }
}
