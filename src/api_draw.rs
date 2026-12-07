//! Draws [`crate::api`]'s markers and areas on the two maps.

use crate::api::{self, MarkerIcon};
use crate::config::Shape;
use crate::frame::Geo;
use crate::outline;
use crate::ui::MapView;
use crate::view::{self, View};
use mod_api::DrawContext;

const RIM: u32 = 0xFF_141414;
/// An area's fill: its colour, faint.
const FILL: u32 = 0x30_000000;

/// One marker's shape at `(x, y)`, reaching `r` pixels from its middle.
fn icon(draw: &mut dyn DrawContext, x: f32, y: f32, r: f32, argb: u32, shape: MarkerIcon) {
    match shape {
        MarkerIcon::Square => {
            let s = r - 0.5;
            draw.fill(
                [x - s - 1.0, y - s - 1.0, 2.0 * s + 2.0, 2.0 * s + 2.0],
                RIM,
            );
            draw.fill([x - s, y - s, 2.0 * s, 2.0 * s], argb);
        }
        MarkerIcon::Cross => {
            draw.fill([x - r - 1.0, y - 2.0, 2.0 * r + 2.0, 4.0], RIM);
            draw.fill([x - 2.0, y - r - 1.0, 4.0, 2.0 * r + 2.0], RIM);
            draw.fill([x - r, y - 1.0, 2.0 * r, 2.0], argb);
            draw.fill([x - 1.0, y - r, 2.0, 2.0 * r], argb);
        }
        MarkerIcon::Letter(c) => {
            let letter = c.to_string();
            let tw = draw.text_width(&letter);
            let half = (tw / 2.0 + 1.0).max(4.5);
            draw.fill([x - half, y - 4.5, 2.0 * half, 9.0], 0xE0_141414);
            draw.text(
                &letter,
                [(x - tw / 2.0 + 0.5).round(), (y - 3.5).round()],
                argb,
                false,
            );
        }
        // The diamond, and any shape added later and not drawn here yet.
        _ => crate::diamond(draw, x, y, r, argb),
    }
}

/// On the minimap, centred at `centre` with `k` GUI pixels to a map pixel: far ones sit on
/// its edge, as waypoints do.
pub(crate) fn minimap(
    draw: &mut dyn DrawContext,
    dimension: &str,
    v: &View,
    g: Geo,
    shape: Shape,
    k: f32,
    centre: [f32; 2],
) {
    for m in api::visible(dimension) {
        let (du, dv) = v.map_of(f64::from(m.pos[0]) + 0.5, f64::from(m.pos[2]) + 0.5);
        // A letter's tile is wider than the other shapes, so it stops further in.
        let inset = if matches!(m.icon, MarkerIcon::Letter(_)) {
            (5.0 / k).max(3.0)
        } else {
            3.0
        };
        let (du, dv, edge) = view::clamp_to_map(g, shape, du, dv, inset);
        let r = if edge { 2.0 } else { 3.0 };
        let (x, y) = (centre[0] + du * k, centre[1] + dv * k);
        icon(draw, x, y, r, 0xFF00_0000 | m.color, m.icon);
    }
}

/// On the world map: the marker, with its label under the pointer or when zoomed in.
pub(crate) fn world_map(
    draw: &mut dyn DrawContext,
    dimension: &str,
    map: &MapView,
    size: [f32; 2],
    mouse: [f32; 2],
) {
    let [w, h] = size;
    for m in api::visible(dimension) {
        let (x, y) = map.screen_at(f64::from(m.pos[0]) + 0.5, f64::from(m.pos[2]) + 0.5, w, h);
        if x < -8.0 || y < -8.0 || x > w + 8.0 || y > h + 8.0 {
            continue;
        }
        icon(draw, x, y, 4.0, 0xFF00_0000 | m.color, m.icon);
        let near = (mouse[0] - x).abs() < 6.0 && (mouse[1] - y).abs() < 6.0;
        if !m.label.is_empty() && (near || map.zoom <= 3) {
            let tw = draw.text_width(&m.label);
            draw.fill([x - tw / 2.0 - 2.0, y + 6.0, tw + 4.0, 10.0], 0x90_000000);
            draw.text(
                &m.label,
                [(x - tw / 2.0).round(), (y + 7.0).round()],
                0xFF_FFFFFF,
                false,
            );
        }
    }
}

/// A convex shape of any number of corners, as quads fanned from its first.
fn polygon(draw: &mut dyn DrawContext, mut points: Vec<[f32; 2]>, argb: u32) {
    let n = points.len();
    if n < 3 {
        return;
    }
    // Wound the way `crate::diamond`'s quads are.
    let area: f32 = (0..n)
        .map(|i| {
            let (a, b) = (points[i], points[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum();
    if area < 0.0 {
        points.reverse();
    }
    for i in (1..n - 1).step_by(2) {
        let last = (i + 2).min(n - 1);
        draw.quad([points[0], points[i], points[i + 1], points[last]], argb);
    }
}

/// Areas on the minimap: fills, then outlines a GUI pixel wide, both cut to its shape.
pub(crate) fn minimap_areas(
    draw: &mut dyn DrawContext,
    dimension: &str,
    v: &View,
    g: Geo,
    shape: Shape,
    k: f32,
    centre: [f32; 2],
) {
    let r = g.map as f32 / 2.0;
    // Nothing further than this in blocks, east-west or north-south, can show however the
    // map is turned.
    let reach = f64::from(r * v.bpp) * std::f64::consts::SQRT_2 + 1.0;
    let near = |x0: i64, z0: i64, x1: i64, z1: i64| {
        (x0 * 16) as f64 <= v.cx + reach
            && (x1 * 16) as f64 >= v.cx - reach
            && (z0 * 16) as f64 <= v.cz + reach
            && (z1 * 16) as f64 >= v.cz - reach
    };
    let map = |x: i64, z: i64| {
        let (du, dv) = v.map_of((x * 16) as f64, (z * 16) as f64);
        [du, dv]
    };
    // Half a GUI pixel, in map pixels.
    let half = 0.5 / k;
    let mut paint = |points: Vec<[f32; 2]>, argb: u32| {
        let points = outline::clip(points, shape, r)
            .into_iter()
            .map(|[du, dv]| [centre[0] + du * k, centre[1] + dv * k])
            .collect();
        polygon(draw, points, argb);
    };
    for a in api::areas(dimension) {
        if a.area.fill {
            for &[x0, x1, z] in &a.runs {
                if near(x0, z, x1, z + 1) {
                    let corners = vec![map(x0, z), map(x1, z), map(x1, z + 1), map(x0, z + 1)];
                    paint(corners, FILL | a.area.color);
                }
            }
        }
        for &[x0, z0, x1, z1] in &a.edges {
            if !near(x0, z0, x1, z1) {
                continue;
            }
            let (from, to) = (map(x0, z0), map(x1, z1));
            let (du, dv) = (to[0] - from[0], to[1] - from[1]);
            let len = du.hypot(dv).max(1e-6);
            // Along the line and across it, half a pixel each, so corners close.
            let (au, av) = (du / len * half, dv / len * half);
            let corners = vec![
                [from[0] - au + av, from[1] - av - au],
                [to[0] + au + av, to[1] + av - au],
                [to[0] + au - av, to[1] + av + au],
                [from[0] - au - av, from[1] - av + au],
            ];
            paint(corners, 0xFF00_0000 | a.area.color);
        }
    }
}

/// Areas on the world map: fills and outlines, then the labels (zoomed in, or with the
/// pointer over the area).
pub(crate) fn world_map_areas(
    draw: &mut dyn DrawContext,
    dimension: &str,
    map: &MapView,
    size: [f32; 2],
    mouse: [f32; 2],
) {
    let [w, h] = size;
    let screen = |x: i64, z: i64| map.screen_at((x * 16) as f64, (z * 16) as f64, w, h);
    // A rectangle by its corners, left out if it is off the screen and cut to it if not.
    let rect = |draw: &mut dyn DrawContext, a: (f32, f32), b: (f32, f32), argb: u32| {
        let (x0, y0) = (a.0.max(-2.0), a.1.max(-2.0));
        let (x1, y1) = (b.0.min(w + 2.0), b.1.min(h + 2.0));
        if x1 > x0 && y1 > y0 {
            draw.fill([x0, y0, x1 - x0, y1 - y0], argb);
        }
    };
    let areas = api::areas(dimension);
    for a in &areas {
        if a.area.fill {
            for &[x0, x1, z] in &a.runs {
                rect(draw, screen(x0, z), screen(x1, z + 1), FILL | a.area.color);
            }
        }
        for &[x0, z0, x1, z1] in &a.edges {
            let (from, to) = (screen(x0, z0), screen(x1, z1));
            rect(
                draw,
                (from.0 - 0.5, from.1 - 0.5),
                (to.0 + 0.5, to.1 + 0.5),
                0xFF00_0000 | a.area.color,
            );
        }
    }
    let (px, pz) = map.world_at(mouse[0], mouse[1], w, h);
    let pointed = [(px / 16.0).floor() as i32, (pz / 16.0).floor() as i32];
    for a in &areas {
        if a.area.label.is_empty() || !(map.zoom <= 3 || outline::holds(&a.area.chunks, pointed)) {
            continue;
        }
        let (x, y) = map.screen_at(a.centre[0], a.centre[1], w, h);
        let tw = draw.text_width(&a.area.label);
        if x + tw / 2.0 < 0.0 || y < -8.0 || x - tw / 2.0 > w || y > h + 8.0 {
            continue;
        }
        draw.fill([x - tw / 2.0 - 2.0, y - 5.0, tw + 4.0, 10.0], 0x90_000000);
        draw.text(
            &a.area.label,
            [(x - tw / 2.0).round(), (y - 4.0).round()],
            0xFF_FFFFFF,
            false,
        );
    }
}
