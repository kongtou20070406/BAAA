use super::Bounds;
use super::raster::{Frame, Grid, solve_linear};
use std::sync::OnceLock;

pub(crate) struct Minimap {
    reference: Grid,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Glyph {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
}

fn luminance([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

impl Minimap {
    pub(crate) fn from_jpeg(bytes: &[u8]) -> Result<Self, String> {
        use jpeg_decoder::{Decoder, PixelFormat};
        let mut decoder = Decoder::new(bytes);
        decoder.set_max_decoding_buffer_size(32 * 1024 * 1024);
        let pixels = decoder.decode().map_err(|e| e.to_string())?;
        let info = decoder.info().ok_or("小地图缺少尺寸")?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));
        let channels = match info.pixel_format {
            PixelFormat::L8 => 1,
            PixelFormat::RGB24 => 3,
            _ => return Err("小地图像素格式无效".into()),
        };
        let max_side = width.max(height);
        let (w, h) = (159 * width / max_side, 159 * height / max_side);
        if w < 20 || h < 20 {
            return Err("小地图尺寸无效".into());
        }
        // Area resize, including fractional boundary pixels, matches the in-game minimap texture.
        let grid = Grid::from_fn(w, h, |x, y| {
            let (x0, x1) = (
                x as f32 * width as f32 / w as f32,
                (x + 1) as f32 * width as f32 / w as f32,
            );
            let (y0, y1) = (
                y as f32 * height as f32 / h as f32,
                (y + 1) as f32 * height as f32 / h as f32,
            );
            let mut sum = 0.;
            for j in y0 as usize..(y1.ceil() as usize).min(height) {
                let dy = y1.min((j + 1) as f32) - y0.max(j as f32);
                for i in x0 as usize..(x1.ceil() as usize).min(width) {
                    let idx = (j * width + i) * channels;
                    let gray = if channels == 1 {
                        pixels[idx] as f32
                    } else {
                        luminance([
                            pixels[idx] as f32,
                            pixels[idx + 1] as f32,
                            pixels[idx + 2] as f32,
                        ])
                    };
                    sum += dy * (x1.min((i + 1) as f32) - x0.max(i as f32)) * gray;
                }
            }
            sum / ((x1 - x0) * (y1 - y0))
        });
        let mut reference = grid.highpass(1.4);
        let mean = reference.values.iter().sum::<f32>() / reference.values.len() as f32;
        for v in &mut reference.values {
            *v -= mean;
        }
        let norm = reference
            .values
            .iter()
            .map(|v| v * v)
            .sum::<f32>()
            .sqrt()
            .max(1.);
        for v in &mut reference.values {
            *v /= norm;
        }
        Ok(Self { reference })
    }

    fn register(
        &self,
        frame: &Frame<'_>,
        cached: Option<(usize, usize)>,
    ) -> Option<(usize, usize)> {
        let r = &self.reference;
        let (ex, ey) = (6 + (159 - r.w) / 2, frame.h - 6 - (159 + r.h) / 2);
        let (left, top) = (ex.saturating_sub(10), ey.saturating_sub(12));
        let (right, bottom) = ((ex + 10 + r.w).min(frame.w), (ey + 12 + r.h).min(frame.h));
        let search = Grid::from_fn(right - left, bottom - top, |x, y| {
            luminance(frame.rgb(x + left, y + top))
        })
        .highpass(1.4);
        let n = (r.w * r.h) as f32;
        let score = |x: usize, y: usize| {
            let (mut dot, mut sum, mut sq) = (0., 0., 0.);
            for j in 0..r.h {
                let i = (y + j) * search.w + x;
                for (a, b) in search.values[i..i + r.w]
                    .iter()
                    .zip(&r.values[j * r.w..(j + 1) * r.w])
                {
                    dot += a * b;
                    sum += a;
                    sq += a * a;
                }
            }
            dot / (sq - sum * sum / n).max(1.).sqrt()
        };
        if let Some((x, y)) = cached
            && x >= left
            && y >= top
            && x + r.w <= right
            && y + r.h <= bottom
            && score(x - left, y - top) >= 0.45
        {
            return cached;
        }
        let mut best = (0.45, None);
        for y in 0..=search.h - r.h {
            for x in 0..=search.w - r.w {
                let v = score(x, y);
                if v >= best.0 {
                    best = (v, Some((left + x, top + y)));
                }
            }
        }
        best.1
    }

    /// Registered north-up minimap rectangle in the original client pixels.
    pub(crate) fn screen_rect(
        &self,
        w: usize,
        h: usize,
        bgra: &[u8],
    ) -> Option<(f32, f32, f32, f32)> {
        let f = Frame::new(w, h, bgra)?;
        let (x, y) = self.register(&f, None)?;
        let (sx, sy) = (w as f32 / f.w as f32, h as f32 / f.h as f32);
        Some((
            x as f32 * sx,
            y as f32 * sy,
            self.reference.w as f32 * sx,
            self.reference.h as f32 * sy,
        ))
    }

    pub(super) fn find(
        &self,
        f: &Frame<'_>,
        b: Bounds,
        cached: Option<(usize, usize)>,
    ) -> Option<(Glyph, (usize, usize))> {
        let (bx, by) = self.register(f, cached)?;
        let (w, h) = (self.reference.w, self.reference.h);
        let green = Grid::from_fn(w, h, |x, y| {
            let [r, g, b] = f.rgb(bx + x, by + y);
            (g - 0.5 * (r + b)).max(0.)
        })
        .highpass(3.);
        let [cx, cy, yaw, len, ..] = detect(&green)?;
        // The midpoint of the short, near edge is the camera's ground seed (not a viewport corner).
        let (s, c) = yaw.to_radians().sin_cos();
        let u = (cx + 0.5 - 0.5 * len * s) / w as f32;
        let v = (cy + 0.5 + 0.5 * len * c) / h as f32;
        Some((
            Glyph {
                x: b.xmin + u * (b.xmax - b.xmin),
                z: b.zmin + v * (b.zmax - b.zmin),
                yaw,
            },
            (bx, by),
        ))
    }
}

type Shape = [f32; 8]; // centre x/y, yaw, depth, far/near width, stroke sigma, amplitude
fn stroke(w: usize, h: usize, p: Shape) -> Grid {
    let [cx, cy, yaw, len, far, near, sigma, amp] = p;
    let (s, c) = yaw.to_radians().sin_cos();
    let vertex = |a: f32, b: f32| [cx + a * s + b * c, cy - a * c + b * s];
    let poly = [
        vertex(len / 2., -far / 2.),
        vertex(len / 2., far / 2.),
        vertex(-len / 2., near / 2.),
        vertex(-len / 2., -near / 2.),
    ];
    let edges = std::array::from_fn::<_, 4, _>(|i| {
        let [x, y] = poly[i];
        let (dx, dy) = (poly[(i + 1) % 4][0] - x, poly[(i + 1) % 4][1] - y);
        (x, y, dx, dy, 1. / (dx * dx + dy * dy).max(1e-5))
    });
    Grid::from_fn(w, h, |x, y| {
        let mut d: f32 = 1e4;
        for (x0, y0, dx, dy, inv) in edges {
            let (u, v) = (x as f32 - x0, y as f32 - y0);
            let a = ((u * dx + v * dy) * inv).clamp(0., 1.);
            d = d.min((u - a * dx).powi(2) + (v - a * dy).powi(2));
        }
        amp * (-0.5 * d / (sigma * sigma)).exp()
    })
}

struct Kernel {
    taps: Vec<(usize, usize, f32)>,
}
fn bank() -> &'static [Kernel] {
    static BANK: OnceLock<Vec<Kernel>> = OnceLock::new();
    BANK.get_or_init(|| {
        (0..36)
            .map(|n| {
                let g = stroke(
                    25,
                    25,
                    [12., 12., n as f32 * 10. - 180., 8.8, 16.5, 3., 0.83, 1.],
                )
                .highpass(2.);
                let norm = g.values.iter().map(|v| v * v).sum::<f32>().sqrt();
                let mut taps: Vec<_> = g
                    .values
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (i % 25, i / 25, v / norm))
                    .collect();
                taps.sort_unstable_by(|a, b| b.2.abs().total_cmp(&a.2.abs()));
                Kernel { taps }
            })
            .collect()
    })
}

fn detect(g: &Grid) -> Option<Shape> {
    let pad = Grid::from_fn(g.w + 24, g.h + 24, |x, y| {
        if (12..g.w + 12).contains(&x) && (12..g.h + 12).contains(&y) {
            g.get(x - 12, y - 12)
        } else {
            0.
        }
    });
    let templates = bank();
    let offsets: Vec<Vec<_>> = templates
        .iter()
        .map(|k| k.taps.iter().map(|&(x, y, v)| (y * pad.w + x, v)).collect())
        .collect();
    let correlation = |n: usize, x: usize, y: usize, count: usize| {
        let region = &pad.values[y * pad.w + x..];
        offsets[n][..count]
            .iter()
            .map(|&(off, weight)| weight * region[off])
            .sum::<f32>()
    };
    // Stride-2 sparse search, then evaluate the full normalized 25x25 kernel at each finalist.
    let mut coarse = Vec::with_capacity(18);
    for n in (0..36).step_by(2) {
        let mut best = (f32::NEG_INFINITY, 0, 0, n);
        for y in (0..g.h).step_by(2) {
            for x in (0..g.w).step_by(2) {
                let v = correlation(n, x, y, 64);
                if v > best.0 {
                    best = (v, x, y, n);
                }
            }
        }
        coarse.push(best);
    }
    coarse.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
    let mut best = (f32::NEG_INFINITY, 0, 0, 0);
    for &(_, cx, cy, j) in &coarse[..6] {
        for n in [(j + 35) % 36, j, (j + 1) % 36] {
            for y in cy.saturating_sub(2)..=(cy + 2).min(g.h - 1) {
                for x in cx.saturating_sub(2)..=(cx + 2).min(g.w - 1) {
                    let v = correlation(n, x, y, 625);
                    if v > best.0 {
                        best = (v, x, y, n);
                    }
                }
            }
        }
    }
    if best.0 < 60. {
        return None;
    }
    let (_, x, y, n) = best;
    let (left, top) = (x.saturating_sub(14), y.saturating_sub(14));
    let (w, h) = ((x + 15).min(g.w) - left, (y + 15).min(g.h) - top);
    let init = [
        (x - left) as f32,
        (y - top) as f32,
        n as f32 * 10. - 180.,
        8.8,
        16.5,
        3.,
        0.95,
        29.,
    ];
    let obs = Grid::from_fn(w, h, |i, j| g.get(i + left, j + top));
    let mut p = init;
    let lo = [p[0] - 3., p[1] - 3., p[2] - 18., 6., 12., 0.05, 0.5, 5.];
    let hi = [p[0] + 3., p[1] + 3., p[2] + 18., 14., 21., 7., 1.8, 85.];
    let delta = [0.08, 0.08, 0.25, 0.1, 0.1, 0.1, 0.025, 0.25];
    for _ in 0..8 {
        let base = stroke(w, h, p).highpass(3.);
        let deriv = std::array::from_fn::<_, 8, _>(|i| {
            let mut q = p;
            q[i] += delta[i];
            let mut d = stroke(w, h, q).highpass(3.);
            for (v, b) in d.values.iter_mut().zip(&base.values) {
                *v = (*v - b) / delta[i];
            }
            d
        });
        let mut lhs = [[0.; 8]; 8];
        let mut rhs = [0.; 8];
        for i in 0..w * h {
            let e = obs.values[i] - base.values[i];
            let weight = 1. / (1. + (e / 3.5).powi(2)).sqrt();
            let row = std::array::from_fn::<_, 8, _>(|k| deriv[k].values[i]);
            for j in 0..8 {
                let a = weight * row[j];
                rhs[j] += a * e;
                for (entry, v) in lhs[j].iter_mut().zip(row) {
                    *entry += a * v;
                }
            }
        }
        for (i, damping) in [1., 1., 0.04, 1., 0.5, 0.5, 6., 0.1]
            .into_iter()
            .enumerate()
        {
            lhs[i][i] += damping;
        }
        let step = solve_linear(lhs, rhs)?;
        for (i, cap) in [1., 1., 5., 1.5, 2., 1.5, 0.3, 8.].into_iter().enumerate() {
            p[i] = (p[i] + step[i].clamp(-cap, cap)).clamp(lo[i], hi[i]);
        }
        if step[..6].iter().map(|v| v * v).sum::<f32>() < 0.0007 {
            break;
        }
    }
    p[0] += left as f32;
    p[1] += top as f32;
    Some(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matched_green_trapezoid_recovers_center_and_yaw() {
        let source = [63.4, 34.7, 46., 8.8, 16.5, 3., 0.9, 40.];
        let mut observed = stroke(159, 79, source);
        // A brighter, isolated green unit icon is not a camera.
        for y in 22..26 {
            for x in 102..106 {
                observed.values[y * observed.w + x] = 90.;
            }
        }
        let found = detect(&observed.highpass(3.)).expect("camera trapezoid");
        assert!((found[0] - source[0]).hypot(found[1] - source[1]) < 1.);
        assert!(super::super::angle_delta(found[2], source[2]).abs() < 2.);
        assert!(detect(&Grid::from_fn(159, 79, |_, _| 0.)).is_none());
    }
}
