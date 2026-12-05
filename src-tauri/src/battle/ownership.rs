//! Resolve ownership by projecting map objective outlines onto a registered minimap.

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use super::model::{ObjectiveState, ObjectiveStates};

#[derive(Debug, Deserialize)]
pub(super) struct Map {
    bounds: Bounds,
    objectives: Vec<Objective>,
    layouts: BTreeMap<String, Vec<u32>>,
}

#[derive(Debug, Deserialize)]
struct Bounds {
    xmin: f32,
    xmax: f32,
    zmin: f32,
    zmax: f32,
}

#[derive(Debug, Deserialize)]
struct Objective {
    uid: u32,
    outline: Vec<[f32; 2]>,
}

pub(super) struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub bgra: &'a [u8],
}

type Rect = (f32, f32, f32, f32);

const STATES: [ObjectiveState; 3] = [
    ObjectiveState::Ally,
    ObjectiveState::Enemy,
    ObjectiveState::Neutral,
];

impl Map {
    pub(super) fn decode(bytes: &[u8]) -> Option<Self> {
        serde_json::from_slice(bytes).ok()
    }

    fn layout(&self, count: usize, preferred: Option<&str>) -> Option<BTreeSet<u32>> {
        let matching = |ids: &Vec<u32>| {
            (ids.len() == count)
                .then(|| ids.iter().copied().collect::<BTreeSet<_>>())
                .filter(|uids| uids.len() == count)
        };
        if let Some(key) = preferred {
            return matching(self.layouts.get(key)?);
        }
        let mut candidates = self.layouts.values().filter_map(matching);
        let first = candidates.next()?;
        candidates.all(|uids| uids == first).then_some(first)
    }

    pub(super) fn resolve(
        &self,
        counts: [usize; 3],
        preferred_layout: Option<&str>,
        minimap: Option<(&Frame<'_>, Rect)>,
    ) -> ObjectiveStates {
        let total = counts.iter().sum();
        let Some(layout) = self.layout(total, preferred_layout) else {
            return ObjectiveStates::new();
        };
        let objectives: Vec<_> = self
            .objectives
            .iter()
            .filter(|obj| layout.contains(&obj.uid))
            .collect();
        if total == 0
            || objectives.len() != total
            || objectives
                .iter()
                .map(|obj| obj.uid)
                .collect::<BTreeSet<_>>()
                != layout
        {
            return ObjectiveStates::new();
        }
        if let Some(state) = STATES
            .into_iter()
            .find(|state| counts[state.index()] == total)
        {
            return layout.into_iter().map(|uid| (uid, state)).collect();
        }
        let Some((frame, rect)) = minimap.filter(|(frame, rect)| frame.contains(*rect)) else {
            return ObjectiveStates::new();
        };
        let mut observed = [0; 3];
        let states = objectives
            .into_iter()
            .filter_map(|obj| {
                let polygon = obj
                    .outline
                    .iter()
                    .map(|&point| self.bounds.project(point, rect))
                    .collect::<Option<Vec<_>>>()?;
                let state = frame.outline_state(&polygon)?;
                observed[state.index()] += 1;
                Some((obj.uid, state))
            })
            .collect();
        if observed
            .into_iter()
            .zip(counts)
            .any(|(seen, expected)| seen > expected)
        {
            return ObjectiveStates::new();
        }
        states
    }
}

#[cfg(windows)]
pub(super) mod runtime {
    use std::collections::HashMap;

    use tauri::AppHandle;

    use super::*;
    use crate::ar::Minimap;
    use crate::map_assets::{map_key, read};

    #[derive(Deserialize)]
    struct IndexEntry {
        scene: String,
        slug: String,
    }

    pub(in crate::battle) struct RegisteredMap {
        map: Map,
        minimap: Option<Minimap>,
    }

    impl RegisteredMap {
        pub(in crate::battle) fn resolve(
            &self,
            counts: [usize; 3],
            preferred: Option<&str>,
            frame: &Frame<'_>,
        ) -> ObjectiveStates {
            let registration = if counts.iter().filter(|&&n| n != 0).count() > 1
                && self.map.layout(counts.iter().sum(), preferred).is_some()
            {
                self.minimap
                    .as_ref()
                    .and_then(|map| map.screen_rect(frame.width, frame.height, frame.bgra))
                    .map(|rect| (frame, rect))
            } else {
                None
            };
            self.map.resolve(counts, preferred, registration)
        }
    }

    #[derive(Default)]
    pub(in crate::battle) struct Cache {
        index: Option<Vec<IndexEntry>>,
        maps: HashMap<String, Option<RegisteredMap>>,
    }

    impl Cache {
        pub(in crate::battle) fn get(
            &mut self,
            app: &AppHandle,
            name: &str,
        ) -> Option<&RegisteredMap> {
            let index = self.index.get_or_insert_with(|| {
                read(app, "replay-maps/index.json")
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                    .unwrap_or_default()
            });
            let key = map_key(name);
            let slug = &index
                .iter()
                .find(|entry| map_key(&entry.scene) == key || map_key(&entry.slug) == key)?
                .slug;
            self.maps
                .entry(slug.clone())
                .or_insert_with(|| {
                    let map =
                        Map::decode(&read(app, &format!("replay-maps/{slug}/map.json")).ok()?)?;
                    let minimap = read(app, &format!("replay-maps/{slug}/minimap.jpg"))
                        .ok()
                        .and_then(|bytes| Minimap::from_jpeg(&bytes).ok());
                    Some(RegisteredMap { map, minimap })
                })
                .as_ref()
        }
    }
}

impl Bounds {
    fn project(&self, [x, z]: [f32; 2], (left, top, width, height): Rect) -> Option<[f32; 2]> {
        let u = (x - self.xmin) / (self.xmax - self.xmin);
        let v = (z - self.zmin) / (self.zmax - self.zmin);
        ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
            .then_some([left + u * width - 0.5, top + v * height - 0.5])
    }
}

fn outline_color([b, g, r]: [u8; 3]) -> Option<ObjectiveState> {
    let [b, g, r] = [i32::from(b), i32::from(g), i32::from(r)];
    if b >= 150 && g >= 115 && b - r >= 45 && g - r >= 30 {
        Some(ObjectiveState::Ally)
    } else if r >= 155 && r - g >= 55 && r - b >= 40 {
        Some(ObjectiveState::Enemy)
    } else if r.min(g).min(b) >= 195 && r.max(g).max(b) - r.min(g).min(b) <= 20 {
        Some(ObjectiveState::Neutral)
    } else {
        None
    }
}

impl Frame<'_> {
    fn contains(&self, (x, y, w, h): Rect) -> bool {
        x >= 0.0
            && y >= 0.0
            && w >= 40.0
            && h >= 40.0
            && x + w <= self.width as f32
            && y + h <= self.height as f32
    }

    fn color_at(&self, x: i32, y: i32) -> Option<ObjectiveState> {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return None;
        }
        let start = (y as usize * self.width + x as usize) * 4;
        outline_color(self.bgra.get(start..start + 3)?.try_into().ok()?)
    }

    fn outline_state(&self, polygon: &[[f32; 2]]) -> Option<ObjectiveState> {
        if polygon.len() < 3 {
            return None;
        }
        let mut votes = [0.0; 3];
        let mut perimeter = 0.0;
        // Registration searches a 576-row raster; one search pixel spans more
        // native pixels on taller clients. Allow for that quantization.
        let scale = (self.height as f32 / 576.0).max(1.0);
        for (&[x, y], &[next_x, next_y]) in polygon.iter().zip(polygon.iter().cycle().skip(1)) {
            let (dx, dy) = (next_x - x, next_y - y);
            let length = dx.hypot(dy);
            let steps = (length / 1.5).ceil() as u32;
            if steps == 0 {
                continue;
            }
            perimeter += length;
            let weight = length / steps as f32;
            for step in 0..steps {
                let t = (step as f32 + 0.5) / steps as f32;
                let (px, py) = (x + t * dx, y + t * dy);
                let sample = |offset: f32| {
                    self.color_at(
                        (px - offset * dy / length).round() as i32,
                        (py + offset * dx / length).round() as i32,
                    )
                };
                let near = [
                    sample(0.0),
                    sample(-0.5 * scale),
                    sample(0.5 * scale),
                    sample(-1.2 * scale),
                    sample(1.2 * scale),
                ];
                let far = [sample(-2.0 * scale), sample(2.0 * scale)];
                for state in STATES {
                    if near.contains(&Some(state)) && far != [Some(state); 2] {
                        votes[state.index()] += weight;
                    }
                }
            }
        }
        // Require the color to follow most of the perimeter. A competing outline
        // color or an isolated terrain/UI feature is insufficient.
        STATES.into_iter().find(|&state| {
            perimeter >= 12.0
                && votes[state.index()] >= 0.60 * perimeter
                && STATES
                    .into_iter()
                    .filter(|&other| other != state)
                    .all(|other| votes[other.index()] < 0.20 * perimeter)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ObjectiveState::{Ally, Enemy, Neutral};

    const RECT: Rect = (28.5, 60.5, 100.0, 100.0);
    const WIDTH: usize = 160;
    const HEIGHT: usize = 180;

    fn map() -> Map {
        Map::decode(
            br#"{
          "bounds":{"xmin":0,"xmax":100,"zmin":-100,"zmax":0},
          "objectives":[
            {"uid":91,"outline":[[10,-90],[23,-90],[23,-80],[10,-80]]},
            {"uid":7,"outline":[[75,-75],[90,-75],[90,-60],[75,-60]]},
            {"uid":45,"outline":[[25,-25],[40,-25],[40,-10],[25,-10]]}
          ],
          "layouts":{"matchmaking":[45,7,91],"1v1":[7,45]}
        }"#,
        )
        .expect("test map")
    }

    fn frame(colors: [Option<[u8; 4]>; 3]) -> Vec<u8> {
        let mut pixels = vec![55; WIDTH * HEIGHT * 4];
        // Hand-placed in screen coordinates, independent of the production projection.
        for ((x0, y0, x1, y1), color) in [(38, 70, 51, 80), (103, 85, 118, 100), (53, 135, 68, 150)]
            .into_iter()
            .zip(colors)
        {
            let Some(color) = color else { continue };
            for y in y0..=y1 {
                for x in x0..=x1 {
                    if x == x0 || x == x1 || y == y0 || y == y1 {
                        let at = (y * WIDTH + x) * 4;
                        pixels[at..at + 4].copy_from_slice(&color);
                    }
                }
            }
        }
        pixels
    }

    #[test]
    fn outline_colors_track_uid_when_ownership_is_permuted() {
        let blue = [255, 226, 26, 255];
        let red = [90, 70, 247, 255];
        let white = [244, 244, 244, 255];
        let resolve = |colors| {
            let bgra = frame(colors);
            let screen = Frame {
                width: WIDTH,
                height: HEIGHT,
                bgra: &bgra,
            };
            map().resolve([1, 1, 1], Some("matchmaking"), Some((&screen, RECT)))
        };
        assert_eq!(
            resolve([Some(red), Some(white), Some(blue)]),
            BTreeMap::from([(7, Neutral), (45, Ally), (91, Enemy)])
        );
        assert_eq!(
            resolve([Some(blue), Some(red), Some(white)]),
            BTreeMap::from([(7, Enemy), (45, Neutral), (91, Ally)])
        );
        assert_eq!(
            resolve([Some(blue), None, Some(white)]),
            BTreeMap::from([(45, Neutral), (91, Ally)])
        );
        assert!(resolve([Some(blue), Some(blue), Some(white)]).is_empty());
    }

    #[test]
    fn uniform_results_require_a_matching_unambiguous_layout() {
        let mut map = map();
        for state in STATES {
            let mut counts = [0; 3];
            counts[state.index()] = 3;
            assert_eq!(
                map.resolve(counts, Some("matchmaking"), None),
                BTreeMap::from([(7, state), (45, state), (91, state)])
            );
        }
        assert!(map.resolve([0, 0, 2], Some("matchmaking"), None).is_empty());
        assert!(map.resolve([0, 0, 0], None, None).is_empty());
        assert_eq!(
            map.resolve([0, 0, 2], None, None),
            BTreeMap::from([(7, Neutral), (45, Neutral)])
        );
        map.layouts.insert("2v2".to_owned(), vec![7, 91]);
        assert!(map.resolve([0, 0, 2], None, None).is_empty());
    }

    #[test]
    fn bundled_map_uses_its_ranked_uids_and_registers_the_minimap_texture() {
        const JPEG: &[u8] = include_bytes!("../../../public/replay-maps/klaipeda/minimap.jpg");
        let map = Map::decode(include_bytes!(
            "../../../public/replay-maps/klaipeda/map.json"
        ))
        .expect("bundled map");
        let ranked = map.resolve([0, 0, 9], Some("matchmaking"), None);
        assert_eq!(ranked.len(), 9);
        assert!(ranked.values().all(|&state| state == Neutral));
        assert!(map.resolve([0, 0, 8], Some("matchmaking"), None).is_empty());

        let mut jpeg = jpeg_decoder::Decoder::new(JPEG);
        let pixels = jpeg.decode().expect("minimap JPEG");
        let meta = jpeg.info().expect("minimap dimensions");
        assert_eq!(meta.pixel_format, jpeg_decoder::PixelFormat::L8);
        let (width, height) = (usize::from(meta.width), usize::from(meta.height));
        let (w, h) = (
            159 * width / width.max(height),
            159 * height / width.max(height),
        );
        let (left, top) = (6 + (159 - w) / 2, 576 - 6 - (159 + h) / 2);
        let mut bgra = vec![128; 1024 * 576 * 4];
        for y in 0..h {
            for x in 0..w {
                // Supersample the bundled texture at client minimap size.
                let mut gray = 0;
                for sy in 0..8 {
                    for sx in 0..8 {
                        let src_x = ((16 * x + 2 * sx + 1) * width) / (16 * w);
                        let src_y = ((16 * y + 2 * sy + 1) * height) / (16 * h);
                        gray += u32::from(pixels[src_y * width + src_x]);
                    }
                }
                let gray = (gray / 64) as u8;
                let pixel = 4 * ((top + y) * 1024 + left + x);
                bgra[pixel..pixel + 4].copy_from_slice(&[gray, gray, gray, 255]);
            }
        }
        let minimap = crate::ar::Minimap::from_jpeg(JPEG).expect("registration template");
        let expected = (left as f32, top as f32, w as f32, h as f32);
        assert_eq!(minimap.screen_rect(1024, 576, &bgra), Some(expected));
        bgra.fill(30);
        assert!(minimap.screen_rect(1024, 576, &bgra).is_none());
    }
}
