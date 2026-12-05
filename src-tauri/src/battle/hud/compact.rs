//! A calibrated 1024×576 deployment HUD. Each timer character and each score
//! field must match its own degraded glyph template. Other compact scores remain
//! unrecognized until there are fixtures to validate them.

use super::{BoxColor, ObjectiveState, Reading, SideReading, Strip};

// Exact luma samples from the labeled 45:00 / 0 / 0 / 0 / 0 deployment frame.
// Patches omit player cards, names, and the rest of the game image.
const TEMPLATE: &[u8] =
    include_bytes!("../../../../fixtures/battle-hud/hud-compact-deployment-template.luma");
const CELLS: [(i32, i32, i32, i32); 9] = [
    (497, 2, 504, 11), // 4
    (504, 2, 511, 11), // 5
    (511, 2, 514, 11), // :
    (514, 2, 520, 11), // 0
    (520, 2, 527, 11), // 0
    (453, 33, 478, 40),
    (453, 44, 478, 51),
    (548, 33, 573, 40),
    (548, 44, 573, 51),
];

fn box_color((r, g, b): (u8, u8, u8)) -> Option<BoxColor> {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    if b >= 115 && b - r >= 45 && g - r >= 22 {
        Some(BoxColor::Blue)
    } else if r >= 110 && r - b >= 37 && r - g >= 32 {
        Some(BoxColor::Red)
    } else {
        None
    }
}

pub(super) fn marker_color((r, g, b): (u8, u8, u8)) -> Option<ObjectiveState> {
    if g >= 135 && b >= 135 && g.saturating_sub(r) >= 40 && b.saturating_sub(r) >= 40 {
        Some(ObjectiveState::Ally)
    } else if r >= 145 && r.saturating_sub(g) >= 50 && r.saturating_sub(b) >= 40 {
        Some(ObjectiveState::Enemy)
    } else {
        None
    }
}

fn panel(strip: &Strip<'_>, columns: [i32; 3]) -> Option<BoxColor> {
    let color = box_color(strip.rgb(columns[0], 36))?;
    [36, 48]
        .into_iter()
        .all(|y| {
            columns
                .into_iter()
                .all(|x| box_color(strip.rgb(x, y)) == Some(color))
        })
        .then_some(color)
}

fn luma((r, g, b): (u8, u8, u8)) -> f64 {
    let y = (77 * u32::from(r) + 150 * u32::from(g) + 29 * u32::from(b) + 128) / 256;
    f64::from(y)
}

fn matches_cell(
    strip: &Strip<'_>,
    (x0, y0, x1, y1): (i32, i32, i32, i32),
    template: &[u8],
    min_correlation: f64,
) -> bool {
    let pairs = || {
        (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| luma(strip.rgb(x, y))))
            .zip(template.iter().copied().map(f64::from))
    };
    let n = template.len() as f64;
    let (sum, sum_ref) = pairs().fold((0.0, 0.0), |(a, b), (x, r)| (a + x, b + r));
    let (mean, mean_ref) = (sum / n, sum_ref / n);
    let (var, var_ref, covariance) = pairs().fold((0.0, 0.0, 0.0), |(a, b, c), (x, r)| {
        let (x, r) = (x - mean, r - mean_ref);
        (a + x * x, b + r * r, c + x * r)
    });
    let gain = covariance / var_ref;
    // Fit brightness and contrast per cell. Bound the maximum residual as well
    // as correlation so a changed stroke cannot hide in a long score field.
    (0.65..=1.25).contains(&gain)
        && covariance >= min_correlation * (var * var_ref).sqrt()
        && pairs().all(|(x, r)| (x - mean - gain * (r - mean_ref)).abs() <= 24.0)
}

pub(super) fn read_deployment(strip: &Strip<'_>) -> Option<(Reading, [usize; 3])> {
    if panel(strip, [453, 455, 457])? == panel(strip, [548, 550, 552])? {
        return None;
    }
    let mut offset = 0;
    for (index, cell @ (x0, y0, x1, y1)) in CELLS.into_iter().enumerate() {
        let len = ((x1 - x0) * (y1 - y0)) as usize;
        let template = &TEMPLATE[offset..offset + len];
        if !matches_cell(strip, cell, template, if index < 5 { 0.985 } else { 0.975 }) {
            return None;
        }
        offset += len;
    }
    let zero = SideReading {
        conquest: 0,
        destroyed: 0,
        zones: 0,
    };
    let reading = Reading {
        remaining: 45 * 60,
        own: zero,
        enemy: zero,
    };
    let counts = strip.objective_counts_with(reading, true)?;
    Some((reading, counts))
}
