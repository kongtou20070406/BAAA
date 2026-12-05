//! 游戏客户区画面 → 小地图镜头梯形 → 地面目标轮廓 → 地形上的屏幕落点。
//! 相机位置和地图库均用游戏世界单位，北方是 -z，竖直视场角为探针标定的 60°。

mod camera;
mod minimap;
mod raster;
pub mod runtime;

use std::collections::{BTreeMap, BTreeSet};

use serde::Deserialize;

use camera::{Evidence, fit, refine};
use minimap::Glyph;
pub(crate) use minimap::Minimap;
use raster::Frame;

#[derive(Debug, Clone, Copy, Deserialize)]
struct Bounds {
    xmin: f32,
    xmax: f32,
    zmin: f32,
    zmax: f32,
}

#[derive(Debug, Deserialize)]
struct Heights {
    cols: usize,
    rows: usize,
    step: f32,
    origin: [f32; 2],
    scale: f32,
}

#[derive(Debug, Deserialize)]
struct Objective {
    uid: u32,
    outline: Vec<[f32; 2]>,
}

#[derive(Debug, Deserialize)]
struct MapFile {
    bounds: Bounds,
    heights: Heights,
    layouts: BTreeMap<String, BTreeSet<u32>>,
    objectives: Vec<Objective>,
}

const SAMPLES: usize = 24;
type Rim = [[f32; 3]; SAMPLES];

pub struct ArMap {
    config: Heights,
    terrain: Vec<i16>,
    rims: Vec<Rim>,
    minimap: Minimap,
    bounds: Bounds,
}

impl ArMap {
    pub fn load(json: &[u8], heights: &[u8], minimap: &[u8], layout: &str) -> Result<Self, String> {
        let mut meta: MapFile =
            serde_json::from_slice(json.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(json))
                .map_err(|e| e.to_string())?;
        let mut active = meta
            .layouts
            .remove(layout)
            .ok_or("地图缺少当前对局的目标布局")?;
        let count = active.len();
        let grid = meta.heights;
        let b = meta.bounds;
        if grid.rows == 0
            || grid.cols == 0
            || grid.step <= 0.
            || grid.scale <= 0.
            || grid
                .rows
                .checked_mul(grid.cols)
                .and_then(|n| n.checked_mul(2))
                != Some(heights.len())
            || b.xmax <= b.xmin
            || b.zmax <= b.zmin
        {
            return Err("地图边界或地形高度无效".into());
        }
        let mut map = Self {
            minimap: Minimap::from_jpeg(minimap)?,
            terrain: heights
                .chunks_exact(2)
                .map(|v| i16::from_le_bytes([v[0], v[1]]))
                .collect(),
            config: grid,
            bounds: b,
            rims: Vec::new(),
        };
        for objective in meta.objectives {
            if active.remove(&objective.uid)
                && let Some(rim) = map.sample_rim(&objective.outline)
            {
                map.rims.push(rim);
            }
        }
        if map.rims.len() != count || count < 2 {
            return Err("当前布局缺少可用于定位的独立目标轮廓".into());
        }
        Ok(map)
    }

    fn height(&self, x: f32, z: f32) -> f32 {
        let g = &self.config;
        let x = ((x - g.origin[0]) / g.step).clamp(0., (g.cols - 1) as f32);
        let z = ((z - g.origin[1]) / g.step).clamp(0., (g.rows - 1) as f32);
        let (i, j) = (x as usize, z as usize);
        let (k, l) = ((i + 1).min(g.cols - 1), (j + 1).min(g.rows - 1));
        let at = |i, j| f32::from(self.terrain[j * g.cols + i]);
        let (dx, dz) = (x.fract(), z.fract());
        ((1. - dz) * (at(i, j) * (1. - dx) + at(k, j) * dx)
            + dz * (at(i, l) * (1. - dx) + at(k, l) * dx))
            * g.scale
    }

    fn sample_rim(&self, poly: &[[f32; 2]]) -> Option<Rim> {
        if poly.len() < 3 {
            return None;
        }
        let edges: Vec<_> = poly
            .iter()
            .zip(poly.iter().cycle().skip(1))
            .filter_map(|(a, b)| {
                let len = (a[0] - b[0]).hypot(a[1] - b[1]);
                (len > 0.).then_some((a, b, len))
            })
            .collect();
        let total: f32 = edges.iter().map(|e| e.2).sum();
        if total < 1. {
            return None;
        }
        let (mut index, mut start) = (0, 0.);
        Some(std::array::from_fn(|i| {
            let station = (i as f32 + 0.5) / SAMPLES as f32 * total;
            while index + 1 < edges.len() && start + edges[index].2 < station {
                start += edges[index].2;
                index += 1;
            }
            let (a, b, len) = edges[index];
            let t = (station - start) / len;
            let (x, z) = (a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
            [x, self.height(x, z), z]
        }))
    }

    pub fn project(
        &self,
        pose: &Pose,
        x: f32,
        z: f32,
        width: usize,
        height: usize,
    ) -> Option<(f32, f32, f32, f32)> {
        if width == 0 || height == 0 || !x.is_finite() || !z.is_finite() {
            return None;
        }
        let [u, v, depth] = View::new(*pose, width, height).project([x, self.height(x, z), z]);
        let (u, v) = ((u + 0.5) / width as f32, (v + 0.5) / height as f32);
        (depth.is_finite() && depth > 10. && (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v))
            .then(|| (u, v, depth, (1500. / depth).sqrt().clamp(0.68, 1.18)))
    }
}

/// Camera XYZ, clockwise yaw from north and downward pitch, both in degrees.
#[derive(Clone, Copy, Debug)]
pub struct Pose([f32; 5]);

#[derive(Clone, Copy)]
struct View {
    p: Pose,
    sy: f32,
    cy: f32,
    sp: f32,
    cp: f32,
    ox: f32,
    oy: f32,
    focal: f32,
}

impl View {
    fn new(p: Pose, w: usize, h: usize) -> Self {
        let (sy, cy) = p.0[3].to_radians().sin_cos();
        let (sp, cp) = p.0[4].to_radians().sin_cos();
        Self {
            p,
            sy,
            cy,
            sp,
            cp,
            ox: (w as f32 - 1.) / 2.,
            oy: (h as f32 - 1.) / 2.,
            focal: h as f32 * 0.866_025_4,
        }
    }
    #[inline]
    fn project(&self, pt: [f32; 3]) -> [f32; 3] {
        let (x, y, z) = (
            pt[0] - self.p.0[0],
            pt[1] - self.p.0[1],
            pt[2] - self.p.0[2],
        );
        let along = self.sy * x - self.cy * z;
        let depth = self.cp * along - self.sp * y;
        let f = self.focal / depth.max(10.);
        [
            self.ox + f * (self.cy * x + self.sy * z),
            self.oy + f * (-self.sp * along - self.cp * y),
            depth,
        ]
    }
}

fn angle_delta(to: f32, from: f32) -> f32 {
    (to - from + 180.).rem_euclid(360.) - 180.
}

fn smooth(previous: Pose, next: Pose) -> Pose {
    let delta = std::array::from_fn::<_, 5, _>(|i| next.0[i] - previous.0[i]);
    if delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2] > 300. * 300. {
        return next;
    }
    Pose(std::array::from_fn(|i| {
        previous.0[i]
            + 0.72
                * if i == 3 {
                    angle_delta(next.0[i], previous.0[i])
                } else {
                    delta[i]
                }
    }))
}

#[derive(Default)]
pub struct Solver {
    previous: Option<(Glyph, Pose)>,
    map_box: Option<(usize, usize)>,
}

impl Solver {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn solve(&mut self, map: &ArMap, w: usize, h: usize, bgra: &[u8]) -> Option<Pose> {
        // Take first: every failed observation breaks the smoothing chain.
        let previous = self.previous.take();
        let frame = Frame::new(w, h, bgra)?;
        let (glyph, origin) = map.minimap.find(&frame, map.bounds, self.map_box)?;
        self.map_box = Some(origin);
        let evidence = Evidence::new(&frame);
        let tracked = previous.and_then(|(last, p)| {
            let dx = glyph.x - last.x;
            let dz = glyph.z - last.z;
            let dyaw = angle_delta(glyph.yaw, last.yaw);
            if dx.hypot(dz) > 300. || dyaw.abs() > 15. {
                return None;
            }
            let predicted = Pose([p.0[0] + dx, p.0[1], p.0[2] + dz, p.0[3] + dyaw, p.0[4]]);
            let updated = refine(predicted, &map.rims, &evidence);
            evidence.accepts(updated, &map.rims).then_some(updated)
        });
        let next = tracked.or_else(|| fit(glyph, map, &evidence))?;
        let mut pose = next;
        if let Some((_, last)) = previous {
            let filtered = smooth(last, next);
            if evidence.accepts(filtered, &map.rims) {
                pose = filtered;
            }
        }
        self.previous = Some((glyph, pose));
        Some(pose)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const MINI: &[u8] = include_bytes!("../../public/replay-maps/klaipeda/minimap.jpg");

    fn map() -> ArMap {
        let json = br#"{"bounds":{"xmin":-1200,"xmax":1200,"zmin":-2000,"zmax":0},
            "heights":{"cols":2,"rows":2,"origin":[-1200,-2000],"step":2000,"scale":1},
            "layouts":{"matchmaking":[1,2]},
            "objectives":[{"uid":1,"outline":[[-340,-960],[-140,-960],[-140,-790],[-340,-790]]},
                          {"uid":2,"outline":[[110,-1110],[330,-1110],[330,-910],[110,-910]]}]}"#;
        ArMap::load(json, &[0; 8], MINI, "matchmaking").expect("valid test map")
    }

    #[test]
    fn only_active_airbase_objectives_can_contribute_to_the_lock() {
        let config = include_bytes!("../../public/replay-maps/airbase/map.json");
        let heights = include_bytes!("../../public/replay-maps/airbase/terrain-heights.bin");
        let minimap = include_bytes!("../../public/replay-maps/airbase/minimap.jpg");
        let load = |layout| ArMap::load(config, heights, minimap, layout);
        assert_eq!(load("1v1").expect("training layout").rims.len(), 6);
        assert_eq!(load("5v5").expect("full layout").rims.len(), 10);
        assert!(load("missing").is_err());
    }

    #[test]
    fn terrain_projection_uses_height_and_client_aspect() {
        let mut m = map();
        m.terrain = vec![0, 100, 200, 300];
        assert!((m.height(-200., -1000.) - 150.).abs() < 0.001);
        let p = Pose([0., 500., 0., 0., 30.]);
        let project = |w| m.project(&p, 120., -900., w, 576).expect("on screen");
        let a = project(1024);
        let b = project(1600);
        assert!(((a.0 - 0.5) * 1024. - (b.0 - 0.5) * 1600.).abs() < 0.01);
        assert!((a.1 - b.1).abs() < 1e-5 && a.2 > 0.);
        assert!(m.project(&p, 0., 1200., 1024, 576).is_none());
        let old = a.1;
        m.terrain.fill(0);
        assert!(
            m.project(&p, 120., -900., 1024, 576)
                .expect("visible point")
                .1
                > old
        );
    }

    fn rim_pixels(m: &ArMap, p: Pose, colors: &[[u8; 3]]) -> Vec<u8> {
        let mut buf = vec![30; 1024 * 576 * 4];
        let view = View::new(p, 1024, 576);
        for (rim, color) in m.rims.iter().zip(colors) {
            for (a, b) in rim.iter().zip(rim.iter().cycle().skip(1)) {
                let [x, y, _] = view.project(*a);
                let [u, v, _] = view.project(*b);
                let n = ((x - u).hypot(y - v) * 2.).ceil() as usize;
                for i in 0..=n {
                    let t = i as f32 / n.max(1) as f32;
                    let xx = (x + t * (u - x)).round() as usize;
                    let yy = (y + t * (v - y)).round() as usize;
                    for j in yy - 1..=yy + 1 {
                        for k in xx - 1..=xx + 1 {
                            let offset = 4 * (1024 * j + k);
                            buf[offset..offset + 3].copy_from_slice(color);
                        }
                    }
                }
            }
        }
        buf
    }

    #[test]
    fn two_independent_colored_contours_are_required() {
        let m = map();
        let p = Pose([0., 650., 0., 0., 35.]);
        let (white, blue, red) = ([250, 250, 250], [252, 154, 28], [44, 35, 248]);
        for (colors, expected) in [
            (&[white][..], false),
            (&[blue, red][..], true),
            (&[white, blue][..], true),
        ] {
            let buf = rim_pixels(&m, p, colors);
            let ev = Evidence::new(&Frame::new(1024, 576, &buf).expect("BGRA"));
            assert_eq!(ev.accepts(p, &m.rims), expected);
            assert!(!ev.accepts(Pose([0., 650., 0., 40., 35.]), &m.rims));
        }
    }

    #[test]
    fn jump_snaps_and_invalid_frames_forget_the_last_lock() {
        let p = Pose([0., 600., 0., 179., 30.]);
        let next = Pose([200., 600., 0., -179., 31.]);
        let filtered = smooth(p, next);
        assert!(
            (0.0..200.0).contains(&filtered.0[0]) && angle_delta(filtered.0[3], 179.).abs() < 2.
        );
        let jump = Pose([301., 600., 0., -179., 31.]);
        assert_eq!(smooth(p, jump).0, jump.0);
        let mut solver = Solver {
            previous: Some((
                Glyph {
                    x: 0.,
                    z: 0.,
                    yaw: 0.,
                },
                p,
            )),
            map_box: None,
        };
        let m = map();
        assert!(solver.solve(&m, 1024, 576, &[]).is_none());
        assert!(solver.previous.is_none());
        assert!(
            solver
                .solve(&m, 1024, 576, &vec![0; 1024 * 576 * 4])
                .is_none()
        );
    }
}
