//! Draws [`crate::api`]'s markers on the two maps.

use crate::api::{self, MarkerIcon};
use crate::config::Shape;
use crate::frame::Geo;
use crate::ui::MapView;
use crate::view::{self, View};
use mod_api::DrawContext;

const RIM: u32 = 0xFF_141414;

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
