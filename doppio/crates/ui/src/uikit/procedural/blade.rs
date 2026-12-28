//! The anatomy of a leaf blade: midrib, side veins, the ladder of small veins between them and the finest net, with the
//! relief, roughness and thickness they give the tissue. The Leaf op draws one blade with it, Leaf Litter thousands.

use super::*;

pub struct Blade {
    /// Side veins on each half.
    pub veins: f32,
    /// How far a side vein climbs towards the tip on its way to the margin, in vein spacings.
    pub sweep: f32,
    /// Half widths at the stalk, in leaf lengths.
    pub lateral: f32,
    pub midrib: f32,
    /// Size of a pixel in leaf lengths: lines never get thinner than what can be drawn.
    pub px: f32,
    pub seed: i32,
}

/// What the leaf is like at one point.
#[derive(Clone, Copy)]
pub struct Tissue {
    /// How much of the vein's colour shows, 0..1.
    pub vein: f32,
    /// Relief of the upper face: the tissue swells between veins that run in furrows.
    pub height: f32,
    /// Light that gets through, 0..1: veins are thicker than the blade.
    pub transmittance: f32,
}

/// Net cells along a leaf.
const NET: i32 = 56;
/// Small cross veins per leaf length.
const LADDER: f32 = 46.0;

/// An anti-aliased line `half` wide; one thinner than a pixel fades instead of breaking up.
pub fn line(distance: f32, half: f32, px: f32) -> f32 {
    let drawn = half.max(px * 0.6);
    (1.0 - smoothstep(drawn - px * 0.6, drawn + px * 0.6, distance)) * (half / drawn)
}

impl Blade {
    /// `t` runs from the stalk (0) to the tip (1), `side` from margin to margin (-1..1), `half` is the half width of the
    /// blade there, in leaf lengths.
    pub fn tissue(&self, t: f32, side: f32, half: f32) -> Tissue {
        let ax = side.abs().min(1.0);
        let across = 0.5 + side * half;
        let wander = perlin2(t, across, 8, 8, self.seed) - 0.5;
        // The two halves do not mirror each other: their veins leave the midrib in turn.
        let stagger = if side > 0.0 { 0.5 } else { 0.0 };
        let k = t * self.veins - self.sweep * ax * (0.65 + 0.35 * ax) + stagger + wander * 0.3;
        let to_vein = (k - k.round()).abs() / self.veins.max(1.0);
        let thin = (1.0 - 0.7 * ax) * (1.0 - 0.5 * t);
        let mid = line(ax * half, self.midrib * (1.0 - 0.75 * t), self.px);
        let lateral = line(to_vein, self.lateral * thin, self.px) * (1.0 - ax.powi(4));

        // The fine nets vanish when a pixel cannot hold them.
        let fine = clamp01(1.0 - self.px * 150.0);
        let (ladder, net) = if fine > 0.0 {
            let strip = rand01(k.floor() as i32, stagger.to_bits() as i32, self.seed + 5);
            let rung = ax * half * LADDER + strip + wander * 1.6;
            let to_rung = (rung - rung.round()).abs() / LADDER;
            let cell = worley(fract(t), fract(across), NET, self.seed + 11, 1.0, false);
            (
                line(to_rung, self.lateral * 0.35, self.px) * fine,
                (1.0 - smoothstep(0.0, 0.14, cell.f2 - cell.f1)) * fine,
            )
        } else {
            (0.0, 0.0)
        };
        let swell = (fract(k) * std::f32::consts::PI).sin() * (1.0 - ax * ax);
        Tissue {
            vein: (mid * 0.75)
                .max(lateral * 0.5)
                .max(ladder * 0.2)
                .max(net * 0.09),
            height: clamp01(
                0.6 + 0.24 * swell + 0.1 * (1.0 - ax)
                    - 0.45 * mid
                    - 0.3 * lateral
                    - 0.1 * ladder
                    - 0.05 * net,
            ),
            transmittance: clamp01(1.0 - (0.8 * mid).max(0.5 * lateral).max(0.25 * ladder)),
        }
    }
}
