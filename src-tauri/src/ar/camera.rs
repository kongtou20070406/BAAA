use super::minimap::Glyph;
use super::raster::{Frame, Grid, solve_linear};
use super::{ArMap, Pose, Rim, SAMPLES, View};

pub(super) struct Evidence {
    levels: [Grid; 3],
    mask: Vec<bool>,
}

impl Evidence {
    pub fn new(f: &Frame<'_>) -> Self {
        let mask = (0..f.w * f.h)
            .map(|i| {
                let (x, y) = (i % f.w, i / f.w);
                let mid = (x as isize - f.w as isize / 2).abs();
                !(y < 68
                    || (mid < 145 && y < 108)
                    || (x >= f.w.saturating_sub(195) && y < 356)
                    || (x < 216 && y > 406)
                    || y > f.h - 22)
            })
            .collect::<Vec<_>>();
        let line = Grid::from_fn(f.w, f.h, |x, y| {
            let [r, g, b] = f.rgb(x, y);
            let white = 0.65 * r.min(g).min(b) + 0.35 * (0.299 * r + 0.587 * g + 0.114 * b);
            // A captured outline can be saturated blue/cyan or red. Chroma must be locally
            // brighter than its background too: an area of blue water provides no rim by itself.
            let red = r - g.max(b);
            let blue = b - r.max(g);
            let cyan = g.min(b) - r;
            white + (red.max(blue).max(cyan) - 24.).max(0.) * 0.95
        });
        let background = line.half().blur(2.25).upsample(f.w, f.h);
        let high = Grid::from_fn(f.w, f.h, |x, y| {
            if mask[y * f.w + x] {
                ((line.get(x, y) - background.get(x, y)) / 58.).clamp(0., 1.6)
            } else {
                0.
            }
        });
        let half = high.half();
        let levels = [
            half.blur(2.).upsample(f.w, f.h),
            half.blur(1.).upsample(f.w, f.h),
            high.blur(0.8),
        ];
        Self { levels, mask }
    }
    fn assess(&self, p: Pose, rims: &[Rim], level: usize) -> (f32, usize) {
        let g = &self.levels[level];
        let view = View::new(p, g.w, g.h);
        let (mut sum, mut weights, mut covered, mut supported) = (0., 0., 0, 0);
        for rim in rims {
            let (mut count, mut response, mut depth_sum) = (0, 0., 0.);
            for pt in rim {
                let [x, y, d] = view.project(*pt);
                depth_sum += d;
                if d <= 10. || x < 1. || y < 1. || x >= (g.w - 2) as f32 || y >= (g.h - 2) as f32 {
                    continue;
                }
                let i = (y + 0.5) as usize * g.w + (x + 0.5) as usize;
                if self.mask[i] {
                    count += 1;
                    response += g.values[i];
                }
            }
            if count <= 7 {
                continue;
            }
            let mean = response / count as f32;
            if count >= 14 {
                covered += 1;
                if mean >= 0.30 {
                    supported += 1;
                }
            }
            let weight = (count - 7) as f32 / (SAMPLES - 7) as f32
                * (1800. / (depth_sum / SAMPLES as f32).max(1.)).clamp(0.35, 1.5);
            sum += mean * weight;
            weights += weight;
        }
        (
            sum / weights.max(1.) - if covered < 2 { 0.5 } else { 0. },
            supported,
        )
    }
    pub fn accepts(&self, p: Pose, rims: &[Rim]) -> bool {
        let (score, supported) = self.assess(p, rims, 2);
        score >= 0.55 && supported >= 2
    }
}

pub(super) fn refine(mut p: Pose, rims: &[Rim], ev: &Evidence) -> Pose {
    let g = &ev.levels[2];
    let delta = [2., 2., 2., 0.1, 0.1];
    for radius in [9., 6., 4., 3., 2., 2.] {
        let view = View::new(p, g.w, g.h);
        let varied = std::array::from_fn::<_, 5, _>(|i| {
            let mut other = p;
            other.0[i] += delta[i];
            View::new(other, g.w, g.h)
        });
        let mut lhs = [[0.; 5]; 5];
        let mut rhs = [0.; 5];
        let mut kept = 0;
        for rim in rims {
            let points = rim.map(|v| view.project(v));
            for (i, [x, y, d]) in points.iter().copied().enumerate() {
                if d <= 70.
                    || x <= radius + 1.
                    || x >= g.w as f32 - 2. - radius
                    || y <= radius + 1.
                    || y >= g.h as f32 - 2. - radius
                {
                    continue;
                }
                let a = points[(i + SAMPLES - 1) % SAMPLES];
                let b = points[(i + 1) % SAMPLES];
                let (nx, ny) = (a[1] - b[1], b[0] - a[0]);
                let inv = 1. / nx.hypot(ny).max(0.01);
                let (nx, ny) = (nx * inv, ny * inv);
                let mut best = (f32::NEG_INFINITY, 0., 0.);
                let mut shift = -radius;
                while shift <= radius + 0.01 {
                    let (u, v) = (x + nx * shift, y + ny * shift);
                    let idx = (v + 0.5) as usize * g.w + (u + 0.5) as usize;
                    if ev.mask[idx] {
                        let strength = g.linear(u, v);
                        let score = strength - 0.045 * (shift / radius).powi(2);
                        if score > best.0 {
                            best = (score, shift, strength);
                        }
                    }
                    shift += 0.75;
                }
                if best.2 <= 0.20 || best.1.abs() >= radius - 0.2 {
                    continue;
                }
                kept += 1;
                let jac = std::array::from_fn::<_, 5, _>(|j| {
                    let q = varied[j].project(rim[i]);
                    ((q[0] - x) * nx + (q[1] - y) * ny) / delta[j]
                });
                let weight = (best.2 - 0.08).max(0.01);
                for j in 0..5 {
                    let a = jac[j] * weight;
                    rhs[j] += a * best.1;
                    for k in 0..5 {
                        lhs[j][k] += a * jac[k];
                    }
                }
            }
        }
        if kept < 12 {
            break;
        }
        for (i, damping) in [0.035, 0.03, 0.035, 1.4, 1.6].into_iter().enumerate() {
            lhs[i][i] += damping * damping;
        }
        let Some(step) = solve_linear(lhs, rhs) else {
            break;
        };
        for (i, cap) in [40., 45., 40., 1.5, 1.5].into_iter().enumerate() {
            p.0[i] += step[i].clamp(-cap, cap);
        }
    }
    p
}

fn diverse(mut candidates: Vec<(f32, Pose)>, count: usize, separation: [f32; 5]) -> Vec<Pose> {
    candidates.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut kept: Vec<Pose> = Vec::with_capacity(count);
    for (_, p) in candidates {
        if kept.iter().all(|q| {
            (0..5)
                .map(|i| ((p.0[i] - q.0[i]) / separation[i]).powi(2))
                .sum::<f32>()
                > 1.
        }) {
            kept.push(p);
            if kept.len() == count {
                break;
            }
        }
    }
    kept
}

pub(super) fn fit(g: Glyph, map: &ArMap, ev: &Evidence) -> Option<Pose> {
    let (s, c) = g.yaw.to_radians().sin_cos();
    let ground = map.height(g.x, g.z);
    let mut candidates = Vec::with_capacity(966);
    for side in [-80., 0., 80.] {
        for forward in [-70., 50.] {
            for height in (340..=1180).step_by(140) {
                for pitch in (8..76).step_by(3) {
                    let p = Pose([
                        g.x + side * c + forward * s,
                        ground + height as f32,
                        g.z + side * s - forward * c,
                        g.yaw,
                        pitch as f32,
                    ]);
                    candidates.push((ev.assess(p, &map.rims, 0).0, p));
                }
            }
        }
    }
    let mut seeds = diverse(candidates, 10, [110., 160., 110., 4., 3.]);
    for (level, step, count, sep) in [
        (1, [38., 65., 38., 1.7, 1.4], 7, [65., 95., 65., 2., 2.]),
        (2, [20., 35., 20., 0.9, 0.7], 4, [35., 50., 35., 1., 1.]),
    ] {
        let mut next = Vec::new();
        for code in 0..243 {
            let mut v = code;
            let offset = std::array::from_fn::<_, 5, _>(|i| {
                let axis = (v % 3) - 1;
                v /= 3;
                step[i] * axis as f32
            });
            if offset.iter().filter(|x| **x != 0.).count() > 3 {
                continue;
            }
            for seed in &seeds {
                let p = Pose(std::array::from_fn(|i| seed.0[i] + offset[i]));
                next.push((ev.assess(p, &map.rims, level).0, p));
            }
        }
        seeds = diverse(next, count, sep);
    }
    seeds
        .into_iter()
        .map(|p| refine(p, &map.rims, ev))
        .filter_map(|p| {
            let (score, support) = ev.assess(p, &map.rims, 2);
            (support >= 2 && score >= 0.55).then_some((score, p))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, p)| p)
}
