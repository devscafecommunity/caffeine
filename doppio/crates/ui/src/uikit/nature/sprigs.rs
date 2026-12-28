//! Twig cards of the library: pictures that hold **whole twigs** instead of one leaf.
//!
//! A crown of single-leaf cards either has leaves three times too large or needs a hundred thousand triangles to look
//! full. Production trees fill their crowns with cards of small twigs. The library's are ordinary recipes of the Nature
//! Generator baked with **Bake Card** ([`super::card`]): open one, change it, bake it again.

pub const BROADLEAF_SPRIGS: &str = "Atlas · Broadleaf Sprigs";
pub const AUTUMN_SPRIGS: &str = "Atlas · Autumn Sprigs";
pub const CONIFER_SPRAYS: &str = "Atlas · Conifer Sprays";
pub const PINE_NEEDLES: &str = "Atlas · Pine Needles";

/// Columns and rows of every library twig card.
pub const LAYOUT: (u32, u32) = (4, 2);

/// The preset a twig card is baked from.
pub fn recipe(name: &str) -> Option<&'static str> {
    [
        (BROADLEAF_SPRIGS, "Broadleaf Twig"),
        (AUTUMN_SPRIGS, "Autumn Twig"),
        (CONIFER_SPRAYS, "Fir Spray"),
        (PINE_NEEDLES, "Pine Tuft"),
    ]
    .into_iter()
    .find_map(|(card, preset)| (card == name).then_some(preset))
}

/// The end of the name Bake Card gives its files; the layout is in it.
pub fn card_stem(slug: &str, (columns, rows): (u32, u32)) -> String {
    format!("{slug}_card_{columns}x{rows}")
}

/// Columns and rows a file name states (`oak_twig_card_4x2.mat`).
pub fn layout_in_name(path: &str) -> Option<(u32, u32)> {
    let stem = std::path::Path::new(path).file_stem()?.to_str()?;
    let (columns, rows) = stem.rsplit('_').next()?.split_once('x')?;
    Some((columns.parse().ok()?, rows.parse().ok()?))
}

/// True for a card of twigs (by card name, or by the file it was baked into).
pub fn is_twig_atlas(name: &str) -> bool {
    let lower = name.to_lowercase();
    let named = ["sprig", "spray", "needles"]
        .iter()
        .any(|word| lower.contains(word));
    named || lower.contains("_card_") && layout_in_name(&lower).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_file_says_what_it_holds() {
        let file = format!("Materials/Nature/{}.mat", card_stem("oak", (4, 2)));
        assert_eq!(layout_in_name(&file), Some((4, 2)));
        assert!(is_twig_atlas(&file));
        assert_eq!(layout_in_name("Materials/oak_bark.mat"), None);
        assert!(!is_twig_atlas("Atlas · Broadleaf"));
    }
}
