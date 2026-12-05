/// The HUD scales with client height. Keep the camera aspect ratio even for ultrawide clients.
pub(super) struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    source_w: usize,
    source_h: usize,
    bgra: &'a [u8],
}

impl<'a> Frame<'a> {
    pub fn new(w: usize, h: usize, bgra: &'a [u8]) -> Option<Self> {
        if w < 320 || h < 180 || w.checked_mul(h)?.checked_mul(4)? != bgra.len() {
            return None;
        }
        let width = (w as f64 * 576. / h as f64).round() as usize;
        (320..=3072).contains(&width).then_some(Self {
            w: width,
            h: 576,
            source_w: w,
            source_h: h,
            bgra,
        })
    }

    #[inline]
    pub fn rgb(&self, x: usize, y: usize) -> [f32; 3] {
        let at = |x: usize, y: usize| {
            let i = 4 * (y * self.source_w + x);
            [
                self.bgra[i + 2] as f32,
                self.bgra[i + 1] as f32,
                self.bgra[i] as f32,
            ]
        };
        if self.w == self.source_w && self.h == self.source_h {
            return at(x, y);
        }
        let sx = ((x as f32 + 0.5) * self.source_w as f32 / self.w as f32 - 0.5).max(0.);
        let sy = ((y as f32 + 0.5) * self.source_h as f32 / self.h as f32 - 0.5).max(0.);
        let (i, j) = (sx as usize, sy as usize);
        let (k, l) = (
            (i + 1).min(self.source_w - 1),
            (j + 1).min(self.source_h - 1),
        );
        let (a, b, c, d) = (at(i, j), at(k, j), at(i, l), at(k, l));
        std::array::from_fn(|n| {
            (a[n] + (b[n] - a[n]) * sx.fract()) * (1. - sy.fract())
                + (c[n] + (d[n] - c[n]) * sx.fract()) * sy.fract()
        })
    }
}

#[derive(Clone)]
pub(super) struct Grid {
    pub w: usize,
    pub h: usize,
    pub values: Vec<f32>,
}

impl Grid {
    pub fn from_fn(w: usize, h: usize, mut f: impl FnMut(usize, usize) -> f32) -> Self {
        let mut values = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                values.push(f(x, y));
            }
        }
        Self { w, h, values }
    }
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> f32 {
        self.values[y * self.w + x]
    }
    #[inline]
    pub fn linear(&self, x: f32, y: f32) -> f32 {
        let (x, y) = (
            x.clamp(0., (self.w - 1) as f32),
            y.clamp(0., (self.h - 1) as f32),
        );
        let (i, j) = (x as usize, y as usize);
        let (k, l) = ((i + 1).min(self.w - 1), (j + 1).min(self.h - 1));
        let (a, b, c, d) = (
            self.get(i, j),
            self.get(k, j),
            self.get(i, l),
            self.get(k, l),
        );
        (a + (b - a) * x.fract()) * (1. - y.fract()) + (c + (d - c) * x.fract()) * y.fract()
    }
    /// Separable Gaussian. Accumulate contiguous rows to keep full-frame CPU work cache-friendly.
    pub fn blur(&self, sigma: f32) -> Self {
        let radius = (sigma * 3.).ceil() as isize;
        let weights: Vec<_> = (-radius..=radius)
            .map(|d| (-(d * d) as f32 / (2. * sigma * sigma)).exp())
            .collect();
        let sum: f32 = weights.iter().sum();
        let mut temp = vec![0.; self.values.len()];
        let mut out = vec![0.; self.values.len()];
        for (n, weight) in weights.into_iter().enumerate() {
            let d = n as isize - radius;
            let weight = weight / sum;
            for (src, dst) in self
                .values
                .chunks_exact(self.w)
                .zip(temp.chunks_exact_mut(self.w))
            {
                let left = (-d).max(0) as usize;
                let right = self.w - d.max(0) as usize;
                for v in &mut dst[..left] {
                    *v += weight * src[0];
                }
                for (v, s) in dst[left..right]
                    .iter_mut()
                    .zip(&src[(left as isize + d) as usize..])
                {
                    *v += weight * s;
                }
                for v in &mut dst[right..] {
                    *v += weight * src[self.w - 1];
                }
            }
        }
        for d in -radius..=radius {
            let weight = (-(d * d) as f32 / (2. * sigma * sigma)).exp() / sum;
            for (y, dst) in out.chunks_exact_mut(self.w).enumerate() {
                let j = (y as isize + d).clamp(0, self.h as isize - 1) as usize * self.w;
                for (v, s) in dst.iter_mut().zip(&temp[j..j + self.w]) {
                    *v += weight * s;
                }
            }
        }
        Self {
            w: self.w,
            h: self.h,
            values: out,
        }
    }
    pub fn highpass(&self, sigma: f32) -> Self {
        let mut result = self.blur(sigma);
        for (x, source) in result.values.iter_mut().zip(&self.values) {
            *x = source - *x;
        }
        result
    }
    pub fn half(&self) -> Self {
        Self::from_fn(self.w / 2, self.h / 2, |x, y| {
            let (x, y) = (2 * x, 2 * y);
            (self.get(x, y) + self.get(x + 1, y) + self.get(x, y + 1) + self.get(x + 1, y + 1))
                * 0.25
        })
    }
    pub fn upsample(&self, w: usize, h: usize) -> Self {
        Self::from_fn(w, h, |x, y| {
            self.linear((x as f32 + 0.5) * 0.5 - 0.5, (y as f32 + 0.5) * 0.5 - 0.5)
        })
    }
}

/// Damped normal equations, small fixed-size systems for the outline and glyph refinements.
pub(super) fn solve_linear<const N: usize>(
    mut a: [[f32; N]; N],
    mut b: [f32; N],
) -> Option<[f32; N]> {
    for k in 0..N {
        let pivot = (k..N).max_by(|&i, &j| a[i][k].abs().total_cmp(&a[j][k].abs()))?;
        a.swap(k, pivot);
        b.swap(k, pivot);
        if a[k][k].abs() < 1e-8 {
            return None;
        }
        let div = a[k][k];
        for entry in &mut a[k][k..] {
            *entry /= div;
        }
        b[k] /= div;
        let row = a[k];
        let rhs = b[k];
        for (r, (target, value)) in a.iter_mut().zip(&mut b).enumerate() {
            if r == k {
                continue;
            }
            let ratio = target[k];
            for (x, y) in target[k..].iter_mut().zip(&row[k..]) {
                *x -= ratio * y;
            }
            *value -= ratio * rhs;
        }
    }
    b.iter().all(|v| v.is_finite()).then_some(b)
}
