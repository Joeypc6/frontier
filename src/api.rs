//! Markers and areas other mods put on Frontier's maps.
//!
//! A marker is a place with a label, a colour and a shape. Each belongs to a *source*, the
//! calling mod's id, so ids only have to be unique within one mod and no mod changes
//! another's markers. They show on the minimap, the world map and in the world, under the
//! player's own waypoints. They are kept in memory only: never written to disk, never in the
//! waypoint list, and all dropped when the player leaves the server or world.
//!
//! An [`Area`] is a set of chunks, drawn on the minimap and the world map as an outline, with
//! a faint fill and a label if asked. Areas have their own ids, and are kept and dropped as
//! markers are. Each counts as one marker toward [`MAX_PER_SOURCE`] and [`MAX_TOTAL`], and its
//! chunks toward [`MAX_CHUNKS_PER_SOURCE`] and [`MAX_CHUNKS_TOTAL`].
//!
//! The functions may be called from any thread. Their signatures use only plain and `std`
//! types, none of the game's or the mod API's, so they stay the same from one Sunrise build
//! to the next.
//!
//! ```ignore
//! use frontier::api::{Marker, MarkerIcon};
//!
//! frontier::api::replace_all("my_mod", vec![
//!     Marker::new("town-1", [120, 70, -340], "minecraft:overworld", "Town")
//!         .color(0x3AB3DA)
//!         .icon(MarkerIcon::Letter('T')),
//! ]);
//! frontier::api::set_area("my_mod",
//!     frontier::api::Area::chunks("town-1", "minecraft:overworld", vec![[7, -22], [8, -22]])
//!         .color(0x3AB3DA)
//!         .fill(true)
//!         .label("Town"),
//! );
//! ```

use crate::outline;
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// The most markers one source can hold, an area counting as one.
pub const MAX_PER_SOURCE: usize = 256;
/// The most markers all sources can hold together, an area counting as one.
pub const MAX_TOTAL: usize = 2048;
/// The most chunks one source's areas can hold together.
pub const MAX_CHUNKS_PER_SOURCE: usize = 4096;
/// The most chunks all sources' areas can hold together.
pub const MAX_CHUNKS_TOTAL: usize = 16384;
/// The longest source, marker or area id, in characters.
pub const MAX_ID_CHARS: usize = 64;
/// Labels are cut to this many characters.
pub const MAX_LABEL_CHARS: usize = 48;

/// One marker. Make it with [`Marker::new`] and the builder methods.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Marker {
    /// Unique within its source; setting the same id again replaces the marker.
    pub id: String,
    /// The block it stands on.
    pub pos: [i32; 3],
    /// The dimension's id, such as `minecraft:overworld` (`minecraft:` may be left out).
    pub dimension: String,
    /// Shown as given, so pass it already translated. Empty for no label.
    pub label: String,
    /// `0xRRGGBB`.
    pub color: u32,
    pub icon: MarkerIcon,
    /// Gone from the maps from this moment on; `None` stays until removed.
    pub expires: Option<Instant>,
}

/// The shape a marker is drawn as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub enum MarkerIcon {
    #[default]
    Diamond,
    Square,
    Cross,
    /// A single character on a dark tile.
    Letter(char),
}

impl Marker {
    /// A white diamond that stays until removed.
    pub fn new(
        id: impl Into<String>,
        pos: [i32; 3],
        dimension: impl Into<String>,
        label: impl Into<String>,
    ) -> Self {
        Self {
            id: id.into(),
            pos,
            dimension: dimension.into(),
            label: label.into(),
            color: 0xFF_FFFF,
            icon: MarkerIcon::default(),
            expires: None,
        }
    }

    /// Sets the colour, `0xRRGGBB`.
    pub fn color(mut self, rgb: u32) -> Self {
        self.color = rgb;
        self
    }

    pub fn icon(mut self, icon: MarkerIcon) -> Self {
        self.icon = icon;
        self
    }

    /// Takes the marker off the maps `after` from now.
    pub fn expires_in(mut self, after: Duration) -> Self {
        self.expires = Instant::now().checked_add(after);
        self
    }
}

/// A set of chunks outlined on the maps. Make it with [`Area::chunks`] and the builder methods.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Area {
    /// Unique among its source's areas; setting the same id again replaces the area.
    pub id: String,
    /// The dimension's id, such as `minecraft:overworld` (`minecraft:` may be left out).
    pub dimension: String,
    /// Chunk coordinates `[x, z]`, in any order. Repeats are ignored.
    pub chunks: Vec<[i32; 2]>,
    /// `0xRRGGBB`.
    pub color: u32,
    /// Whether the chunks are tinted faintly, besides being outlined.
    pub fill: bool,
    /// Shown at the area's middle on the world map. Pass it already translated; empty for none.
    pub label: String,
}

impl Area {
    /// A white outline round `chunks`, with no fill or label.
    pub fn chunks(
        id: impl Into<String>,
        dimension: impl Into<String>,
        chunks: Vec<[i32; 2]>,
    ) -> Self {
        Self {
            id: id.into(),
            dimension: dimension.into(),
            chunks,
            color: 0xFF_FFFF,
            fill: false,
            label: String::new(),
        }
    }

    /// Sets the colour, `0xRRGGBB`.
    pub fn color(mut self, rgb: u32) -> Self {
        self.color = rgb;
        self
    }

    pub fn fill(mut self, fill: bool) -> Self {
        self.fill = fill;
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
}

/// An area with what drawing it needs, worked out once when it is set.
pub(crate) struct AreaShape {
    pub area: Area,
    pub runs: Vec<outline::Run>,
    pub edges: Vec<outline::Edge>,
    /// The block `[x, z]` its label sits on.
    pub centre: [f64; 2],
}

/// Adds `source`'s marker, or replaces the one with the same id. `false` if it was not taken:
/// an empty or too long source or id, or no room left (see [`MAX_PER_SOURCE`], [`MAX_TOTAL`]).
pub fn set(source: &str, marker: Marker) -> bool {
    registry().set(source, marker, Instant::now())
}

/// Makes `markers` the whole of `source`'s list, and answers how many it now holds (ones past
/// the limits are left out).
pub fn replace_all(source: &str, markers: Vec<Marker>) -> usize {
    registry().replace_all(source, markers, Instant::now())
}

/// Removes one of `source`'s markers; `false` if it had none with that id.
pub fn remove(source: &str, id: &str) -> bool {
    registry().remove(source, id)
}

/// Adds `source`'s area, or replaces the one with the same id. `false` if it was not taken: an
/// empty or too long source or id, no chunks, or no room for all of it (an area is never cut
/// short; see the `MAX_` limits). An area it would have replaced then stays.
pub fn set_area(source: &str, area: Area) -> bool {
    registry().set_area(source, area, Instant::now())
}

/// Makes `areas` the whole of `source`'s areas, and answers how many it now holds (ones past
/// the limits are left out). Its markers are not touched.
pub fn replace_areas(source: &str, areas: Vec<Area>) -> usize {
    registry().replace_areas(source, areas, Instant::now())
}

/// Removes one of `source`'s areas; `false` if it had none with that id.
pub fn remove_area(source: &str, id: &str) -> bool {
    registry().remove_area(source, id)
}

/// Removes all of `source`'s markers and areas.
pub fn clear(source: &str) {
    registry().sources.remove(source);
}

/// The areas to draw in `dimension`. The lock is not held while they are drawn.
pub(crate) fn areas(dimension: &str) -> Vec<Arc<AreaShape>> {
    registry().areas(dimension)
}

/// The markers to draw in `dimension`. The lock is not held while they are drawn.
pub(crate) fn visible(dimension: &str) -> Vec<Arc<Marker>> {
    registry().visible(dimension, Instant::now())
}

/// Of [`visible`], the `most` nearest to `from` within `range` blocks (0: any distance),
/// nearest first, each with its distance.
pub(crate) fn nearest(
    dimension: &str,
    from: [f64; 3],
    range: f64,
    most: usize,
) -> Vec<(Arc<Marker>, f64)> {
    let mut near: Vec<_> = visible(dimension)
        .into_iter()
        .map(|m| {
            let d = crate::waypoints::distance(from, m.pos);
            (m, d)
        })
        .filter(|(_, d)| range <= 0.0 || *d <= range)
        .collect();
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    near.truncate(most);
    near
}

/// Drops every source's markers and areas (the player left the server or world).
pub(crate) fn clear_all() {
    registry().sources.clear();
}

static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    sources: BTreeMap::new(),
});

fn registry() -> MutexGuard<'static, Registry> {
    REGISTRY.lock().unwrap_or_else(|e| e.into_inner())
}

/// What each source has, by id.
#[derive(Default)]
struct Registry {
    sources: BTreeMap<String, Source>,
}

#[derive(Default)]
struct Source {
    markers: BTreeMap<String, Arc<Marker>>,
    areas: BTreeMap<String, Arc<AreaShape>>,
}

impl Source {
    /// Markers and areas together.
    fn len(&self) -> usize {
        self.markers.len() + self.areas.len()
    }

    fn chunks(&self) -> usize {
        self.areas.values().map(|a| a.area.chunks.len()).sum()
    }
}

impl Registry {
    fn set(&mut self, source: &str, mut marker: Marker, now: Instant) -> bool {
        if !valid_id(source) || !valid_id(&marker.id) {
            return false;
        }
        let held = self
            .sources
            .get(source)
            .is_some_and(|s| s.markers.contains_key(&marker.id));
        if !held && self.full(source) {
            self.drop_expired(now);
            if self.full(source) {
                return false;
            }
        }
        tidy(&mut marker);
        self.sources
            .entry(source.to_owned())
            .or_default()
            .markers
            .insert(marker.id.clone(), Arc::new(marker));
        true
    }

    fn replace_all(&mut self, source: &str, markers: Vec<Marker>, now: Instant) -> usize {
        if let Some(s) = self.sources.get_mut(source) {
            s.markers.clear();
        }
        for marker in markers {
            self.set(source, marker, now);
        }
        self.sources.get(source).map_or(0, |s| s.markers.len())
    }

    fn remove(&mut self, source: &str, id: &str) -> bool {
        self.sources
            .get_mut(source)
            .is_some_and(|s| s.markers.remove(id).is_some())
    }

    fn set_area(&mut self, source: &str, mut area: Area, now: Instant) -> bool {
        if !valid_id(source) || !valid_id(&area.id) {
            return false;
        }
        outline::sort(&mut area.chunks);
        let n = area.chunks.len();
        if n == 0 {
            return false;
        }
        let old = self
            .sources
            .get(source)
            .and_then(|s| s.areas.get(&area.id))
            .map(|a| a.area.chunks.len());
        let used = self.sources.get(source).map_or(0, Source::chunks);
        let total: usize = self.sources.values().map(Source::chunks).sum();
        let freed = old.unwrap_or(0);
        if used - freed + n > MAX_CHUNKS_PER_SOURCE || total - freed + n > MAX_CHUNKS_TOTAL {
            return false;
        }
        if old.is_none() && self.full(source) {
            self.drop_expired(now);
            if self.full(source) {
                return false;
            }
        }
        tidy_dimension(&mut area.dimension);
        tidy_label(&mut area.label);
        area.color &= 0xFF_FFFF;
        let shape = AreaShape {
            runs: outline::runs(&area.chunks),
            edges: outline::edges(&area.chunks),
            centre: outline::centre(&area.chunks),
            area,
        };
        self.sources
            .entry(source.to_owned())
            .or_default()
            .areas
            .insert(shape.area.id.clone(), Arc::new(shape));
        true
    }

    fn replace_areas(&mut self, source: &str, areas: Vec<Area>, now: Instant) -> usize {
        if let Some(s) = self.sources.get_mut(source) {
            s.areas.clear();
        }
        for area in areas {
            self.set_area(source, area, now);
        }
        self.sources.get(source).map_or(0, |s| s.areas.len())
    }

    fn remove_area(&mut self, source: &str, id: &str) -> bool {
        self.sources
            .get_mut(source)
            .is_some_and(|s| s.areas.remove(id).is_some())
    }

    fn full(&self, source: &str) -> bool {
        self.sources.get(source).map_or(0, Source::len) >= MAX_PER_SOURCE
            || self.sources.values().map(Source::len).sum::<usize>() >= MAX_TOTAL
    }

    fn drop_expired(&mut self, now: Instant) {
        self.sources.retain(|_, s| {
            s.markers.retain(|_, m| m.expires.is_none_or(|at| at > now));
            s.len() > 0
        });
    }

    fn visible(&mut self, dimension: &str, now: Instant) -> Vec<Arc<Marker>> {
        self.drop_expired(now);
        self.sources
            .values()
            .flat_map(|s| s.markers.values())
            .filter(|m| m.dimension == dimension)
            .cloned()
            .collect()
    }

    fn areas(&self, dimension: &str) -> Vec<Arc<AreaShape>> {
        self.sources
            .values()
            .flat_map(|s| s.areas.values())
            .filter(|a| a.area.dimension == dimension)
            .cloned()
            .collect()
    }
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.chars().count() <= MAX_ID_CHARS
}

fn tidy_dimension(dimension: &mut String) {
    if !dimension.contains(':') {
        dimension.insert_str(0, "minecraft:");
    }
}

fn tidy_label(label: &mut String) {
    *label = label
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(MAX_LABEL_CHARS)
        .collect();
}

/// Brings a marker's fields into the shape the maps expect.
fn tidy(marker: &mut Marker) {
    tidy_dimension(&mut marker.dimension);
    tidy_label(&mut marker.label);
    marker.color &= 0xFF_FFFF;
    if let MarkerIcon::Letter(c) = marker.icon {
        if c.is_control() || c.is_whitespace() {
            marker.icon = MarkerIcon::Diamond;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OVERWORLD: &str = "minecraft:overworld";

    fn marker(id: &str) -> Marker {
        Marker::new(id, [1, 64, 2], OVERWORLD, id)
    }

    fn labels(registry: &mut Registry, now: Instant) -> Vec<String> {
        registry
            .visible(OVERWORLD, now)
            .iter()
            .map(|m| m.label.clone())
            .collect()
    }

    #[test]
    fn setting_an_id_again_replaces_it_and_removing_takes_it_away() {
        let (mut r, now) = (Registry::default(), Instant::now());
        assert!(r.set("a", marker("one"), now));
        let mut moved = marker("one");
        moved.label = "moved".into();
        assert!(r.set("a", moved, now));
        assert_eq!(labels(&mut r, now), ["moved"]);
        assert!(r.remove("a", "one"));
        assert!(!r.remove("a", "one"));
        assert!(labels(&mut r, now).is_empty());
    }

    #[test]
    fn sources_do_not_touch_each_other() {
        let (mut r, now) = (Registry::default(), Instant::now());
        assert!(r.set("a", marker("x"), now));
        assert!(r.set("b", marker("x"), now));
        assert_eq!(r.visible(OVERWORLD, now).len(), 2);
        assert_eq!(r.replace_all("a", vec![marker("y"), marker("z")], now), 2);
        assert_eq!(labels(&mut r, now), ["y", "z", "x"]);
        assert!(!r.remove("b", "y"));
        assert_eq!(r.replace_all("a", Vec::new(), now), 0);
        assert_eq!(labels(&mut r, now), ["x"]);
    }

    #[test]
    fn expired_markers_are_dropped() {
        let (mut r, now) = (Registry::default(), Instant::now());
        let mut brief = marker("brief");
        brief.expires = Some(now + Duration::from_secs(5));
        assert!(r.set("a", brief, now));
        assert!(r.set("a", marker("kept"), now));
        assert_eq!(r.visible(OVERWORLD, now + Duration::from_secs(4)).len(), 2);
        assert_eq!(labels(&mut r, now + Duration::from_secs(5)), ["kept"]);
        assert!(!r.remove("a", "brief"));
    }

    #[test]
    fn only_the_dimension_asked_for_shows() {
        let (mut r, now) = (Registry::default(), Instant::now());
        assert!(r.set("a", Marker::new("n", [0; 3], "the_nether", "n"), now));
        assert!(r.set("a", marker("o"), now));
        assert_eq!(labels(&mut r, now), ["o"]);
        assert_eq!(r.visible("minecraft:the_nether", now).len(), 1);
    }

    #[test]
    fn a_source_and_the_whole_are_capped() {
        let (mut r, now) = (Registry::default(), Instant::now());
        let many = |n: usize| (0..n).map(|i| marker(&i.to_string())).collect::<Vec<_>>();
        assert_eq!(
            r.replace_all("a", many(MAX_PER_SOURCE + 5), now),
            MAX_PER_SOURCE
        );
        assert!(!r.set("a", marker("more"), now));
        assert!(
            r.set("a", marker("0"), now),
            "one already held can be replaced"
        );
        for i in 1..MAX_TOTAL / MAX_PER_SOURCE {
            let source = format!("s{i}");
            assert_eq!(
                r.replace_all(&source, many(MAX_PER_SOURCE), now),
                MAX_PER_SOURCE
            );
        }
        assert!(!r.set("late", marker("x"), now));
        assert!(r.remove("a", "0"));
        assert!(r.set("late", marker("x"), now));
    }

    /// `n` chunks in a row.
    fn area(id: &str, n: usize) -> Area {
        let chunks = (0..n as i32).map(|x| [x, 0]).collect();
        Area::chunks(id, OVERWORLD, chunks)
    }

    fn area_ids(registry: &Registry) -> Vec<String> {
        registry
            .areas(OVERWORLD)
            .iter()
            .map(|a| a.area.id.clone())
            .collect()
    }

    #[test]
    fn areas_are_set_replaced_removed_and_cleaned_up() {
        let (mut r, now) = (Registry::default(), Instant::now());
        let odd = Area::chunks("a", "overworld", vec![[1, 0], [0, 0], [1, 0]])
            .color(0xFF12_3456)
            .fill(true)
            .label("x\ny".repeat(40));
        assert!(r.set_area("s", odd, now));
        let a = r.areas(OVERWORLD).remove(0);
        assert_eq!(a.area.chunks, [[0, 0], [1, 0]]);
        assert_eq!(a.area.color, 0x12_3456);
        assert!(a.area.fill);
        assert_eq!(a.area.label.chars().count(), MAX_LABEL_CHARS);
        assert!(a.area.label.starts_with("x yx y"));
        assert!(r.set_area("s", area("a", 3), now));
        assert_eq!(r.areas(OVERWORLD)[0].area.chunks.len(), 3);
        assert!(r.areas("minecraft:the_end").is_empty());
        assert!(!r.set_area("s", area("none", 0), now));
        assert!(!r.set_area("", area("a", 1), now));
        assert!(!r.set_area("s", area("", 1), now));
        assert!(r.remove_area("s", "a"));
        assert!(!r.remove_area("s", "a"));
        assert!(r.areas(OVERWORLD).is_empty());
    }

    #[test]
    fn markers_and_areas_are_replaced_apart_and_cleared_together() {
        let (mut r, now) = (Registry::default(), Instant::now());
        // The same id for a marker and an area: they don't meet.
        assert!(r.set("a", marker("x"), now));
        assert!(r.set_area("a", area("x", 1), now));
        assert!(r.set_area("b", area("kept", 1), now));
        assert_eq!(r.replace_all("a", vec![marker("y")], now), 1);
        assert_eq!(area_ids(&r), ["x", "kept"]);
        assert_eq!(r.replace_areas("a", vec![area("z", 2)], now), 1);
        assert_eq!(labels(&mut r, now), ["y"]);
        assert_eq!(area_ids(&r), ["z", "kept"]);
        assert!(!r.remove("a", "z"));
        assert!(!r.remove_area("a", "y"));
        // As `clear` does.
        r.sources.remove("a");
        assert!(labels(&mut r, now).is_empty());
        assert_eq!(area_ids(&r), ["kept"]);
    }

    #[test]
    fn areas_are_capped_by_chunks_and_never_cut() {
        let (mut r, now) = (Registry::default(), Instant::now());
        assert!(!r.set_area("a", area("huge", MAX_CHUNKS_PER_SOURCE + 1), now));
        assert!(r.areas(OVERWORLD).is_empty());
        assert!(r.set_area("a", area("big", MAX_CHUNKS_PER_SOURCE - 2), now));
        assert!(!r.set_area("a", area("three", 3), now));
        assert!(r.set_area("a", area("two", 2), now));
        // A replacement may use the room the old one had; one too big leaves the old one.
        assert!(!r.set_area("a", area("two", 3), now));
        assert_eq!(r.sources["a"].chunks(), MAX_CHUNKS_PER_SOURCE);
        assert!(r.set_area("a", area("two", 1), now));
        for i in 1..MAX_CHUNKS_TOTAL / MAX_CHUNKS_PER_SOURCE {
            assert!(r.set_area(&format!("s{i}"), area("x", MAX_CHUNKS_PER_SOURCE), now));
        }
        assert!(!r.set_area("late", area("x", 2), now));
        assert!(r.set_area("late", area("x", 1), now));
        assert!(r.remove_area("a", "big"));
        assert!(r.set_area("late", area("y", 100), now));
    }

    #[test]
    fn an_area_counts_as_one_marker() {
        let (mut r, now) = (Registry::default(), Instant::now());
        for i in 0..MAX_PER_SOURCE - 1 {
            assert!(r.set("a", marker(&i.to_string()), now));
        }
        assert!(r.set_area("a", area("x", 5), now));
        assert!(!r.set("a", marker("more"), now));
        assert!(!r.set_area("a", area("y", 1), now));
        assert!(
            r.set_area("a", area("x", 6), now),
            "one already held can be replaced"
        );
        assert!(r.remove_area("a", "x"));
        assert!(r.set("a", marker("more"), now));
    }

    #[test]
    fn expired_markers_make_room_for_new_ones() {
        let (mut r, now) = (Registry::default(), Instant::now());
        for i in 0..MAX_PER_SOURCE {
            let mut m = marker(&i.to_string());
            m.expires = Some(now);
            assert!(r.set("a", m, now - Duration::from_secs(1)));
        }
        assert!(r.set("a", marker("new"), now));
        assert_eq!(labels(&mut r, now), ["new"]);
    }

    #[test]
    fn ids_labels_and_colours_are_checked() {
        let (mut r, now) = (Registry::default(), Instant::now());
        assert!(!r.set("", marker("x"), now));
        assert!(!r.set("a", marker(""), now));
        assert!(!r.set(&"s".repeat(MAX_ID_CHARS + 1), marker("x"), now));
        assert!(!r.set("a", marker(&"i".repeat(MAX_ID_CHARS + 1)), now));
        let odd = Marker::new("x", [0; 3], "overworld", "a\nb".repeat(40))
            .color(0xFF12_3456)
            .icon(MarkerIcon::Letter(' '));
        assert!(r.set("a", odd, now));
        let m = r.visible(OVERWORLD, now).remove(0);
        assert_eq!(m.label.chars().count(), MAX_LABEL_CHARS);
        assert!(m.label.starts_with("a ba b"));
        assert_eq!(m.color, 0x12_3456);
        assert_eq!(m.icon, MarkerIcon::Diamond);
    }

    /// The one test of the shared list: the others use their own, so they can run together.
    #[test]
    fn the_public_functions_share_one_list() {
        assert!(set(
            "test_mod",
            Marker::new("near", [3, 64, 0], "test:dim", "near")
        ));
        let far = Marker::new("far", [90, 64, 0], "test:dim", "far");
        assert!(set("test_mod", far.clone()));
        let from = [0.5, 64.0, 0.5];
        let names = |range, most| {
            nearest("test:dim", from, range, most)
                .iter()
                .map(|(m, _)| m.id.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names(0.0, 24), ["near", "far"]);
        assert_eq!(names(50.0, 24), ["near"]);
        assert_eq!(names(0.0, 1), ["near"]);
        assert!(remove("test_mod", "near"));
        clear("test_mod");
        assert!(visible("test:dim").is_empty());
        assert_eq!(replace_all("test_mod", vec![far]), 1);
        let here = Area::chunks("here", "test:dim", vec![[0, 0]]);
        assert!(set_area("test_mod", here.clone()));
        assert_eq!(areas("test:dim").len(), 1);
        assert!(remove_area("test_mod", "here"));
        assert_eq!(replace_areas("test_mod", vec![here.clone()]), 1);
        clear("test_mod");
        assert!(areas("test:dim").is_empty());
        assert!(set_area("test_mod", here));
        clear_all();
        assert!(visible("test:dim").is_empty());
        assert!(areas("test:dim").is_empty());
    }
}
