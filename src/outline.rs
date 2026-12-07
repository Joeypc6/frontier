//! The geometry of a set of chunks: its rows (for the fill), its outline, its middle, and
//! cutting a shape down to the minimap.

use crate::config::Shape;
use std::collections::BTreeSet;

/// Chunks `x0..x1` of row `z`: `[x0, x1, z]`.
pub(crate) type Run = [i64; 3];
/// A straight piece of outline between two chunk corners, `[x0, z0, x1, z1]`, level or upright.
pub(crate) type Edge = [i64; 4];

/// Sorts chunks `[x, z]` by row, then column, and drops repeats. The others expect this.
pub(crate) fn sort(chunks: &mut Vec<[i32; 2]>) {
    chunks.sort_unstable_by_key(|c| (c[1], c[0]));
    chunks.dedup();
}

/// Whether sorted `chunks` holds `[x, z]`.
pub(crate) fn holds(chunks: &[[i32; 2]], [x, z]: [i32; 2]) -> bool {
    chunks
        .binary_search_by_key(&(z, x), |c| (c[1], c[0]))
        .is_ok()
}

/// Sorted `chunks` as rows of neighbours.
pub(crate) fn runs(chunks: &[[i32; 2]]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for &[x, z] in chunks {
        let (x, z) = (i64::from(x), i64::from(z));
        match out.last_mut() {
            Some(run) if run[2] == z && run[1] == x => run[1] = x + 1,
            _ => out.push([x, x + 1, z]),
        }
    }
    out
}

/// The sides of `chunks` with no chunk of the set across them, so holes are outlined too.
/// Pieces in line with each other are joined.
pub(crate) fn edges(chunks: &[[i32; 2]]) -> Vec<Edge> {
    let set: BTreeSet<(i64, i64)> = chunks
        .iter()
        .map(|&[x, z]| (i64::from(x), i64::from(z)))
        .collect();
    // One chunk side each, as (the line it is on, where along it).
    let (mut level, mut upright) = (Vec::new(), Vec::new());
    for &(x, z) in &set {
        if !set.contains(&(x, z - 1)) {
            level.push((z, x));
        }
        if !set.contains(&(x, z + 1)) {
            level.push((z + 1, x));
        }
        if !set.contains(&(x - 1, z)) {
            upright.push((x, z));
        }
        if !set.contains(&(x + 1, z)) {
            upright.push((x + 1, z));
        }
    }
    let level = join(level)
        .into_iter()
        .map(|[line, a, b]| [a, line, b, line]);
    let upright = join(upright)
        .into_iter()
        .map(|[line, a, b]| [line, a, line, b]);
    level.chain(upright).collect()
}

/// Unit pieces `(line, at)` as `[line, from, to]`.
fn join(mut sides: Vec<(i64, i64)>) -> Vec<[i64; 3]> {
    sides.sort_unstable();
    let mut out: Vec<[i64; 3]> = Vec::new();
    for (line, at) in sides {
        match out.last_mut() {
            Some(piece) if piece[0] == line && piece[2] == at => piece[2] = at + 1,
            _ => out.push([line, at, at + 1]),
        }
    }
    out
}

/// The mean of the chunks' middles, as a block `[x, z]`.
pub(crate) fn centre(chunks: &[[i32; 2]]) -> [f64; 2] {
    let n = chunks.len().max(1) as f64;
    let sum = |i: usize| chunks.iter().map(|c| f64::from(c[i])).sum::<f64>();
    [(sum(0) / n + 0.5) * 16.0, (sum(1) / n + 0.5) * 16.0]
}

/// Straight sides used for the round minimap.
const ROUND_SIDES: usize = 32;

/// The part of convex polygon `poly` inside a minimap reaching `r` from its middle at `(0, 0)`.
pub(crate) fn clip(mut poly: Vec<[f32; 2]>, shape: Shape, r: f32) -> Vec<[f32; 2]> {
    let sides = match shape {
        Shape::Square => 4,
        Shape::Round => ROUND_SIDES,
    };
    let step = std::f32::consts::TAU / sides as f32;
    // The distance to each side, which keeps the many-sided shape inside the circle.
    let reach = match shape {
        Shape::Square => r,
        Shape::Round => r * (step / 2.0).cos(),
    };
    for side in 0..sides {
        let (s, c) = (side as f32 * step).sin_cos();
        // How far past this side a point is.
        let past = |p: [f32; 2]| p[0] * c + p[1] * s - reach;
        if poly.iter().all(|&p| past(p) <= 0.0) {
            continue;
        }
        let mut kept = Vec::with_capacity(poly.len() + 1);
        for (i, &a) in poly.iter().enumerate() {
            let b = poly[(i + 1) % poly.len()];
            let (pa, pb) = (past(a), past(b));
            if pa <= 0.0 {
                kept.push(a);
            }
            if (pa <= 0.0) != (pb <= 0.0) {
                let t = pa / (pa - pb);
                kept.push([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]);
            }
        }
        poly = kept;
        if poly.is_empty() {
            break;
        }
    }
    poly
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(chunks: &[[i32; 2]]) -> Vec<[i32; 2]> {
        let mut out = chunks.to_vec();
        sort(&mut out);
        out
    }

    /// The outline cut back into single chunk sides, so tests don't depend on the joining.
    fn sides(edges: &[Edge]) -> BTreeSet<Edge> {
        let mut out = BTreeSet::new();
        for &[x0, z0, x1, z1] in edges {
            for x in x0..x1 {
                assert!(out.insert([x, z0, x + 1, z0]), "drawn twice");
            }
            for z in z0..z1 {
                assert!(out.insert([x0, z, x0, z + 1]), "drawn twice");
            }
        }
        out
    }

    #[test]
    fn a_block_of_chunks_has_no_inner_lines() {
        let c = sorted(&[[1, 1], [0, 0], [1, 0], [0, 1], [0, 0]]);
        assert_eq!(c.len(), 4);
        assert_eq!(
            edges(&c),
            [[0, 0, 2, 0], [0, 2, 2, 2], [0, 0, 0, 2], [2, 0, 2, 2]]
        );
        assert_eq!(runs(&c), [[0, 2, 0], [0, 2, 1]]);
        assert_eq!(centre(&c), [16.0, 16.0]);
    }

    #[test]
    fn a_hole_is_outlined_too() {
        let ring: Vec<_> = (-1..2)
            .flat_map(|z| (-1..2).map(move |x| [x, z]))
            .filter(|&c| c != [0, 0])
            .collect();
        let c = sorted(&ring);
        let found = sides(&edges(&c));
        // Twelve sides round the outside, four round the hole.
        assert_eq!(found.len(), 16);
        for side in [[0, 0, 1, 0], [0, 1, 1, 1], [0, 0, 0, 1], [1, 0, 1, 1]] {
            assert!(found.contains(&side), "{side:?}");
        }
        assert_eq!(runs(&c), [[-1, 2, -1], [-1, 0, 0], [1, 2, 0], [-1, 2, 1]]);
        assert!(!holds(&c, [0, 0]));
        assert!(holds(&c, [1, 0]));
    }

    #[test]
    fn chunks_touching_at_a_corner_keep_all_their_sides() {
        let found = sides(&edges(&sorted(&[[0, 0], [1, 1]])));
        let square = |x: i64, z: i64| {
            [
                [x, z, x + 1, z],
                [x, z + 1, x + 1, z + 1],
                [x, z, x, z + 1],
                [x + 1, z, x + 1, z + 1],
            ]
        };
        let both: BTreeSet<Edge> = square(0, 0).into_iter().chain(square(1, 1)).collect();
        assert_eq!(found, both);
    }

    #[test]
    fn the_ends_of_the_world_do_not_overflow() {
        let c = sorted(&[[i32::MAX, i32::MIN], [i32::MIN, i32::MAX]]);
        assert_eq!(sides(&edges(&c)).len(), 8);
        assert_eq!(runs(&c).len(), 2);
    }

    #[test]
    fn shapes_are_cut_to_the_minimap() {
        let square = |a: f32, b: f32| vec![[a, a], [b, a], [b, b], [a, b]];
        let inside = square(-5.0, 5.0);
        assert_eq!(clip(inside.clone(), Shape::Square, 10.0), inside);
        assert_eq!(clip(inside.clone(), Shape::Round, 10.0), inside);
        assert!(clip(square(20.0, 30.0), Shape::Square, 10.0).is_empty());
        for p in clip(square(-100.0, 100.0), Shape::Square, 10.0) {
            assert!(p[0].abs() <= 10.001 && p[1].abs() <= 10.001);
        }
        let round = clip(square(-100.0, 100.0), Shape::Round, 10.0);
        assert!(round.len() >= ROUND_SIDES);
        for p in round {
            assert!(p[0].hypot(p[1]) <= 10.001);
        }
    }
}
