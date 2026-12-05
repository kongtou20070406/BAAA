//! 从游戏窗口顶部的画面里读出计分 HUD 上的数字。
//!
//! 版面按 2560×1600 标定：计时在顶部正中，下面两行各有左右两个带底色的数字框（上行占点分，
//! 下行本阶段击杀值），再下面一排点位标记。其它分辨率按客户区高度等比换算，没有在实机上验证过。
//! 数字用内置模板逐个比对；任何一处读不出来就整体放弃，由调用方当作“HUD 不在画面上”。

use std::sync::OnceLock;

use serde::Deserialize;

use super::model::{ObjectiveState, Reading, SideReading};

mod compact;

/// 标定分辨率下需要的画面行数（客户区顶部）。
pub const BASE_ROWS: f32 = 172.0;
pub const BASE_HEIGHT: f32 = 1600.0;
const BASE_WIDTH: f32 = 2560.0;
const BASE_CENTER: f32 = 1280.0;

const GRID_W: usize = 10;
const GRID_H: usize = 16;
/// 数字是纯白的，底色和阴影都暗得多。
const WHITE: u8 = 235;
/// 与最接近的模板相差超过这个值，就认为这里不是数字。
const MAX_DISTANCE: f32 = 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Score,
    Timer,
}

impl Kind {
    /// 单个字符的最大宽度；更宽的是粘在一起的几个数字。
    fn max_width(self) -> f32 {
        match self {
            Kind::Score => 12.0,
            Kind::Timer => 16.0,
        }
    }

    fn digit_width(self) -> f32 {
        match self {
            Kind::Score => 10.2,
            Kind::Timer => 14.0,
        }
    }
}

struct Template {
    kind: Kind,
    label: char,
    mean: Vec<f32>,
}

#[derive(Deserialize)]
struct RawTemplate {
    kind: String,
    label: String,
    mean: Vec<f32>,
}

fn templates() -> &'static [Template] {
    static TEMPLATES: OnceLock<Vec<Template>> = OnceLock::new();
    TEMPLATES.get_or_init(|| {
        let raw: Vec<RawTemplate> =
            serde_json::from_str(include_str!("templates.json")).expect("内置的数字模板");
        raw.into_iter()
            .filter(|t| t.mean.len() == GRID_W * GRID_H)
            .filter_map(|t| {
                let kind = match t.kind.as_str() {
                    "score" => Kind::Score,
                    "timer" => Kind::Timer,
                    _ => return None,
                };
                Some(Template {
                    kind,
                    label: t.label.chars().next()?,
                    mean: t.mean,
                })
            })
            .collect()
    })
}

/// 游戏客户区顶部的一条画面，自上而下，每像素 BGRA 四字节。
pub struct Strip<'a> {
    pub width: usize,
    pub height: usize,
    pub bgra: &'a [u8],
    /// 窗口水平中线在这条画面里的横坐标。
    pub center_x: f32,
    /// 客户区高度 ÷ 1600。
    pub scale: f32,
}

type Rect = (i32, i32, i32, i32);

struct Run {
    rect: Rect,
    /// 每一列里白色像素的个数。
    weights: Vec<u16>,
}

impl Strip<'_> {
    fn rgb(&self, x: i32, y: i32) -> (u8, u8, u8) {
        if x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return (0, 0, 0);
        }
        let at = (y as usize * self.width + x as usize) * 4;
        match self.bgra.get(at..at + 3) {
            Some(p) => (p[2], p[1], p[0]),
            None => (0, 0, 0),
        }
    }

    fn white(&self, x: i32, y: i32) -> bool {
        let (r, g, b) = self.rgb(x, y);
        r.min(g).min(b) >= WHITE
    }

    fn x(&self, base: f32) -> i32 {
        (self.center_x + (base - BASE_CENTER) * self.scale).round() as i32
    }

    fn y(&self, base: f32) -> i32 {
        (base * self.scale).round() as i32
    }

    fn rect(&self, base: (f32, f32, f32, f32)) -> Rect {
        (
            self.x(base.0),
            self.y(base.1),
            self.x(base.2),
            self.y(base.3),
        )
    }

    /// 矩形里由空列隔开的白色笔画，自左向右。
    fn runs(&self, (x0, y0, x1, y1): Rect) -> Vec<Run> {
        let mut runs = Vec::new();
        let mut start: Option<i32> = None;
        let mut weights = Vec::new();
        let (mut top, mut bottom) = (i32::MAX, i32::MIN);
        for x in x0..=x1 {
            let mut count = 0u16;
            if x < x1 {
                for y in y0..y1 {
                    if self.white(x, y) {
                        count += 1;
                        top = top.min(y);
                        bottom = bottom.max(y);
                    }
                }
            }
            if count > 0 {
                start.get_or_insert(x);
                weights.push(count);
            } else if let Some(from) = start.take() {
                runs.push(Run {
                    rect: (from, top, x, bottom + 1),
                    weights: std::mem::take(&mut weights),
                });
                (top, bottom) = (i32::MAX, i32::MIN);
            }
        }
        runs
    }

    /// 把粘连的数字在预期分界附近最细的一列切开。
    fn split(&self, run: &Run, kind: Kind) -> Vec<Rect> {
        let (x0, top, x1, bottom) = run.rect;
        let width = (x1 - x0) as usize;
        if width as f32 <= kind.max_width() * self.scale {
            return vec![run.rect];
        }
        let count = ((width as f32 / (kind.digit_width() * self.scale)).round() as usize).max(2);
        let mut cuts = vec![0usize];
        for part in 1..count {
            let guess = (part * width + count / 2) / count;
            let from = (cuts[part - 1] + 3).max(guess.saturating_sub(3));
            let to = (width.saturating_sub(3)).min(guess + 4);
            let cut = (from..to)
                .min_by_key(|&i| (run.weights[i], i.abs_diff(guess)))
                .unwrap_or(guess);
            cuts.push(cut);
        }
        cuts.push(width);
        cuts.windows(2)
            .filter(|pair| pair[1] >= pair[0] + 2)
            .map(|pair| (x0 + pair[0] as i32, top, x0 + pair[1] as i32, bottom))
            .collect()
    }

    /// 把一个字符缩放到固定网格：每格取源区域的面积平均亮度。
    fn glyph(&self, (x0, y0, x1, y1): Rect) -> [f32; GRID_W * GRID_H] {
        let (w, h) = ((x1 - x0) as f32, (y1 - y0) as f32);
        let mut out = [0.0; GRID_W * GRID_H];
        for j in 0..GRID_H {
            let (ya, yb) = (
                j as f32 * h / GRID_H as f32,
                (j + 1) as f32 * h / GRID_H as f32,
            );
            for i in 0..GRID_W {
                let (xa, xb) = (
                    i as f32 * w / GRID_W as f32,
                    (i + 1) as f32 * w / GRID_W as f32,
                );
                let (mut total, mut weight) = (0.0f32, 0.0f32);
                let mut sy = ya.floor();
                while sy < yb && sy < h {
                    let wy = yb.min(sy + 1.0) - ya.max(sy);
                    let mut sx = xa.floor();
                    while sx < xb && sx < w {
                        let wx = xb.min(sx + 1.0) - xa.max(sx);
                        let (r, g, b) = self.rgb(x0 + sx as i32, y0 + sy as i32);
                        total += f32::from(r.min(g).min(b)) * wx * wy;
                        weight += wx * wy;
                        sx += 1.0;
                    }
                    sy += 1.0;
                }
                out[j * GRID_W + i] = if weight > 0.0 { total / weight } else { 0.0 };
            }
        }
        // 拉伸到 0..255：底色随场景变，字形的相对明暗不变。
        let (lo, hi) = out
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &v| (lo.min(v), hi.max(v)));
        if hi - lo < 1.0 {
            return [0.0; GRID_W * GRID_H];
        }
        for value in &mut out {
            *value = (*value - lo) * 255.0 / (hi - lo);
        }
        out
    }

    fn text(&self, base: (f32, f32, f32, f32), kind: Kind) -> Option<String> {
        let min_height = (8.0 * self.scale).round() as i32;
        let mut text = String::new();
        for run in self.runs(self.rect(base)) {
            if run.rect.3 - run.rect.1 < min_height {
                continue;
            }
            for rect in self.split(&run, kind) {
                let glyph = self.glyph(rect);
                let (distance, label) = templates()
                    .iter()
                    .filter(|t| t.kind == kind)
                    .map(|t| {
                        let sum: f32 = t.mean.iter().zip(&glyph).map(|(a, b)| (a - b).abs()).sum();
                        (sum / glyph.len() as f32, t.label)
                    })
                    .min_by(|a, b| a.0.total_cmp(&b.0))?;
                if distance > MAX_DISTANCE {
                    return None;
                }
                text.push(label);
            }
        }
        (!text.is_empty()).then_some(text)
    }

    fn number(&self, base: (f32, f32, f32, f32)) -> Option<i32> {
        let text = self.text(base, Kind::Score)?;
        (text.len() <= 6).then(|| text.parse().ok()).flatten()
    }

    /// 顶栏依次显示青色方块、白色中立标记、红色菱形。图标随数量重排，
    /// 没有地图点位 ID。此处只返回（蓝方点数，红方点数）。
    fn zone_counts(&self) -> (u8, u8) {
        let y = self.y(154.0);
        let (min_width, max_width) = (
            (12.0 * self.scale) as i32,
            (22.0 * self.scale).ceil() as i32,
        );
        let cyan = |pixel| zone_color(pixel) == Some(ObjectiveState::Ally);
        let red = |pixel| zone_color(pixel) == Some(ObjectiveState::Enemy);
        let (mut blue_zones, mut red_zones) = (0u8, 0u8);
        let (mut x, end) = (self.x(1000.0), self.x(1560.0));
        while x < end {
            let pixel = self.rgb(x, y);
            let is_cyan = cyan(pixel);
            if !is_cyan && !red(pixel) {
                x += 1;
                continue;
            }
            let start = x;
            while x < end
                && (if is_cyan {
                    cyan(self.rgb(x, y))
                } else {
                    red(self.rgb(x, y))
                })
            {
                x += 1;
            }
            if (min_width..=max_width).contains(&(x - start)) {
                if is_cyan {
                    blue_zones = blue_zones.saturating_add(1);
                } else {
                    red_zones = red_zones.saturating_add(1);
                }
            }
        }
        (blue_zones, red_zones)
    }

    /// Recover counts only from a complete, regularly spaced row. White sky is rejected
    /// unless the white core has vertical contrast above and below the icon.
    pub(super) fn objective_counts(&self, reading: Reading) -> Option<[usize; 3]> {
        self.objective_counts_with(reading, false)
    }

    fn objective_counts_with(&self, reading: Reading, compact: bool) -> Option<[usize; 3]> {
        use ObjectiveState::{Ally, Enemy, Neutral};

        let white = |(r, g, b): (u8, u8, u8)| r >= 251 && g >= 251 && b >= 251;
        let at = |x, y| self.rgb(x, self.y(y));
        let neutral_at = |x, y| {
            let pixel = at(x, y);
            let (above, below) = (at(x, 144.0), at(x, 164.0));
            if compact {
                let low = |(r, g, b): (u8, u8, u8)| r.min(g).min(b);
                let (r, g, b) = pixel;
                let floor = low(pixel);
                floor >= 208
                    && r.max(g).max(b) - floor <= 40
                    && floor.saturating_sub(low(above).max(low(below))) >= 20
            } else {
                white(pixel) && !white(above) && !white(below)
            }
        };
        let colored_at = |x, y| {
            let pixel = at(x, y);
            if !compact {
                return zone_color(pixel);
            }
            // The dim-HUD path is deployment-only. Reject colored markers that
            // could otherwise make a neutral sub-row look like the whole row.
            let color = compact::marker_color(pixel)?;
            [144.0, 164.0]
                .into_iter()
                .all(|edge| compact::marker_color(at(x, edge)) != Some(color))
                .then_some(color)
        };
        let state = |x| match colored_at(x, 154.0) {
            Some(color)
                if colored_at(x, 151.0) == Some(color) && colored_at(x, 157.0) == Some(color) =>
            {
                Some(color)
            }
            _ if [151.0, 154.0, 157.0].into_iter().all(|y| neutral_at(x, y)) => Some(Neutral),
            _ => None,
        };
        // Measure the full-width run at the center; the off-center samples above are
        // used only to confirm each run's center (a diamond narrows away from its center).
        let center_color =
            |x| colored_at(x, 154.0).or_else(|| neutral_at(x, 154.0).then_some(Neutral));
        let mut counts = [0; 3];
        let mut first = None;
        let mut last = None;
        let mut previous_group = 0;
        let (mut x, end) = (self.x(1000.0).max(0), self.x(1560.0).min(self.width as i32));
        while x < end {
            let Some(color) = center_color(x) else {
                x += 1;
                continue;
            };
            let start = x;
            x += 1;
            while x < end && center_color(x) == Some(color) {
                x += 1;
            }
            let width = (x - start) as f32 / self.scale;
            if !(12.0..=22.0).contains(&width) || state((start + x) / 2) != Some(color) {
                continue;
            }
            let center = (start + x) as f32 * 0.5;
            let group = match color {
                Ally => 0,
                Neutral => 1,
                Enemy => 2,
            };
            if group < previous_group
                || last.is_some_and(|p: f32| {
                    // The gap at a color-group boundary can be wider than the icon pitch.
                    let max_gap = if group == previous_group { 30.0 } else { 34.0 };
                    !(23.0..=max_gap).contains(&((center - p) / self.scale))
                })
            {
                return None;
            }
            first.get_or_insert(center);
            last = Some(center);
            previous_group = group;
            counts[color.index()] += 1;
        }
        let midpoint = (first? + last?) * 0.5;
        // Missing one edge marker shifts the apparent center by half a slot (~13 px).
        (self.height as i32 > self.y(164.0)
            && (midpoint - self.center_x).abs() <= 9.0 * self.scale
            && counts[Ally.index()] == usize::from(reading.own.zones)
            && counts[Enemy.index()] == usize::from(reading.enemy.zones))
        .then_some(counts)
    }
}

fn zone_color((r, g, b): (u8, u8, u8)) -> Option<ObjectiveState> {
    if r < 90 && g > 215 && b > 215 {
        Some(ObjectiveState::Ally)
    } else if r > 200 && g < 140 && b < 160 && r - g > 90 {
        Some(ObjectiveState::Enemy)
    } else {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoxColor {
    Blue,
    Red,
}

fn box_color((r, g, b): (u8, u8, u8)) -> Option<BoxColor> {
    let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
    // 亮背景下约 (110,185,255) 和 (242,116,132)，暗背景下约 (55,152,236) 和 (238,62,45)。
    if b > 190 && b - r > 60 && g > 90 {
        Some(BoxColor::Blue)
    } else if r > 190 && r - b > 60 && g < 170 {
        Some(BoxColor::Red)
    } else {
        None
    }
}

// 各数字框的内侧范围（标定分辨率）。
const TIMER: (f32, f32, f32, f32) = (1222.0, 7.0, 1340.0, 28.0);
const LEFT_CONQUEST: (f32, f32, f32, f32) = (1130.0, 81.0, 1195.0, 100.0);
const LEFT_DESTROYED: (f32, f32, f32, f32) = (1130.0, 110.0, 1195.0, 130.0);
const RIGHT_CONQUEST: (f32, f32, f32, f32) = (1366.0, 81.0, 1431.0, 100.0);
const RIGHT_DESTROYED: (f32, f32, f32, f32) = (1366.0, 110.0, 1431.0, 130.0);

/// 读出一次 HUD。HUD 不在画面上、被遮住或认不出时返回 `None`。
pub fn read(strip: &Strip<'_>) -> Option<Reading> {
    // 数字框左缘内侧是纯底色：一蓝一红才是计分 HUD。蓝色一方是自己。
    let left = box_color(strip.rgb(strip.x(1133.0), strip.y(90.0)))?;
    let right = box_color(strip.rgb(strip.x(1369.0), strip.y(90.0)))?;
    if left == right
        || box_color(strip.rgb(strip.x(1133.0), strip.y(120.0))) != Some(left)
        || box_color(strip.rgb(strip.x(1369.0), strip.y(120.0))) != Some(right)
    {
        return None;
    }
    let timer = strip.text(TIMER, Kind::Timer)?;
    let (minutes, seconds) = timer.split_once(':')?;
    if minutes.is_empty() || minutes.len() > 2 || seconds.len() != 2 {
        return None;
    }
    let (minutes, seconds): (u32, u32) = (minutes.parse().ok()?, seconds.parse().ok()?);
    if seconds > 59 {
        return None;
    }
    let (blue_zones, red_zones) = strip.zone_counts();
    let side = |conquest, destroyed, zones| -> Option<SideReading> {
        let conquest = strip.number(conquest)?;
        let destroyed = strip.number(destroyed)?;
        (conquest <= super::model::MAX_SCORE).then_some(SideReading {
            conquest,
            destroyed,
            zones,
        })
    };
    let left_zones = if left == BoxColor::Blue {
        blue_zones
    } else {
        red_zones
    };
    let right_zones = if left == BoxColor::Blue {
        red_zones
    } else {
        blue_zones
    };
    let left_side = side(LEFT_CONQUEST, LEFT_DESTROYED, left_zones)?;
    let right_side = side(RIGHT_CONQUEST, RIGHT_DESTROYED, right_zones)?;
    let (own, enemy) = if left == BoxColor::Blue {
        (left_side, right_side)
    } else {
        (right_side, left_side)
    };
    Some(Reading {
        remaining: minutes * 60 + seconds,
        own,
        enemy,
    })
}

fn width_scale(width: usize, client_height: usize) -> Option<f32> {
    let aspect = width as f32 / client_height as f32;
    ((1.74..=1.81).contains(&aspect)).then_some(width as f32 / BASE_WIDTH)
}

// A 16:9 width-scaled HUD can be ~11% taller than the height-scaled HUD.
pub(super) const CAPTURE_ROWS: f32 = BASE_ROWS * 1.14;

pub(super) fn read_client(
    width: usize,
    rows: usize,
    client_height: usize,
    bgra: &[u8],
) -> Option<(Reading, Option<[usize; 3]>)> {
    let read_at = |scale| {
        let strip = Strip {
            width,
            height: rows,
            bgra,
            center_x: width as f32 * 0.5,
            scale,
        };
        let reading = read(&strip)?;
        Some((reading, strip.objective_counts(reading)))
    };
    let standard = read_at(client_height as f32 / BASE_HEIGHT);
    if standard.is_some_and(|(_, counts)| counts.is_some()) {
        return standard;
    }
    if let Some(alternate) = width_scale(width, client_height).and_then(read_at)
        && alternate.1.is_some()
    {
        return Some(alternate);
    }
    if width == 1024 && client_height == 576 {
        let strip = Strip {
            width,
            height: rows,
            bgra,
            center_x: 512.0,
            scale: 0.4,
        };
        if let Some((reading, counts)) = compact::read_deployment(&strip) {
            return Some((reading, Some(counts)));
        }
    }
    standard
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::battle::model::status;

    /// 测试画面：2560×1600 回放截图里 x 1040..1520、y 0..172 的一块，RGB 三字节。
    const FIXTURE_WIDTH: usize = 480;
    const FIXTURE_HEIGHT: usize = 172;
    const FIXTURE_LEFT: f32 = 1040.0;

    fn bgra(rgb: &[u8]) -> Vec<u8> {
        assert_eq!(rgb.len(), FIXTURE_WIDTH * FIXTURE_HEIGHT * 3);
        rgb.chunks_exact(3)
            .flat_map(|p| [p[2], p[1], p[0], 255])
            .collect()
    }

    fn read_fixture(rgb: &[u8]) -> Option<Reading> {
        let pixels = bgra(rgb);
        read(&fixture_strip(&pixels))
    }

    fn fixture_strip(pixels: &[u8]) -> Strip<'_> {
        Strip {
            width: FIXTURE_WIDTH,
            height: FIXTURE_HEIGHT,
            bgra: pixels,
            center_x: BASE_CENTER - FIXTURE_LEFT,
            scale: 1.0,
        }
    }

    fn side(conquest: i32, destroyed: i32, zones: u8) -> SideReading {
        SideReading {
            conquest,
            destroyed,
            zones,
        }
    }

    #[test]
    fn reads_scores_timer_and_zones_from_replay_frames() {
        // 回放观察者视角：蓝方在左。数值与同一时刻的服务器数据一致。
        assert_eq!(
            read_fixture(include_bytes!("../../../fixtures/battle-hud/hud-3911.rgb")),
            Some(Reading {
                remaining: 39 * 60 + 11,
                own: side(17, 2445, 4),
                enemy: side(42, 2710, 4),
            })
        );
        assert_eq!(
            read_fixture(include_bytes!("../../../fixtures/battle-hud/hud-3439.rgb")),
            Some(Reading {
                remaining: 34 * 60 + 39,
                own: side(0, 3815, 5),
                enemy: side(73, 4390, 5),
            })
        );
        // 阶段结束前 11 秒：一个点被踩白，画面上还有“阶段 1 将结束于”的横幅。
        assert_eq!(
            read_fixture(include_bytes!("../../../fixtures/battle-hud/hud-3011.rgb")),
            Some(Reading {
                remaining: 30 * 60 + 11,
                own: side(0, 4700, 3),
                enemy: side(56, 6805, 6),
            })
        );
    }

    /// HUD 是半透明的。镜头对着暗处时数字框和点位标记的颜色更深，数字周围也更暗。
    /// 实战画面（2026-12-03）：蓝条上的 3635 曾被读成 3835。
    #[test]
    fn reads_a_six_on_the_bright_bar_of_a_live_match() {
        assert_eq!(
            read_fixture(include_bytes!(
                "../../../fixtures/battle-hud/hud-live-3635.rgb"
            )),
            Some(Reading {
                remaining: 40 * 60 + 22,
                own: side(313, 3635, 5),
                enemy: side(0, 505, 2),
            })
        );
    }

    #[test]
    fn reads_the_hud_over_a_dark_scene() {
        assert_eq!(
            read_fixture(include_bytes!(
                "../../../fixtures/battle-hud/hud-4206-dark.rgb"
            )),
            Some(Reading {
                remaining: 42 * 60 + 6,
                own: side(0, 1115, 1),
                enemy: side(101, 1950, 2),
            })
        );
    }

    #[test]
    fn grouped_markers_leave_objective_identity_unresolved() {
        let mut frame = include_bytes!("../../../fixtures/battle-hud/hud-4206-dark.rgb").to_vec();
        let reading = read_fixture(&frame).expect("dark HUD");
        let dark = status(reading);
        assert_eq!((dark.own.zones, dark.enemy.zones), (1, 2));
        assert!(dark.objective_states.is_empty());
        assert_eq!(
            fixture_strip(&bgra(&frame)).objective_counts(reading),
            Some([1, 2, 7])
        );

        // 灰白中立图标在两组之间。遮住这段以后，未知区域也不能当成某个中立点。
        for y in 146..165 {
            let row = y * FIXTURE_WIDTH * 3;
            frame[row + (1174 - 1040) * 3..row + (1360 - 1040) * 3].fill(0);
        }
        assert_eq!(read_fixture(&frame), Some(reading));
        assert_eq!(fixture_strip(&bgra(&frame)).objective_counts(reading), None);

        let end = read_fixture(include_bytes!("../../../fixtures/battle-hud/hud-3011.rgb"))
            .expect("phase-end HUD");
        let payload = serde_json::to_value(status(end)).expect("battle event");
        assert_eq!(payload["phase"], 1);
        assert_eq!(payload["phaseRemainingSecs"], 11);
        assert_eq!(payload["phaseRemaining"], 11);
        assert_eq!(payload["objectiveStates"], serde_json::json!({}));
    }

    #[test]
    fn counts_full_rows_in_bright_dark_and_live_fixtures() {
        let fixtures: [(&[u8], [usize; 3]); 4] = [
            (
                include_bytes!("../../../fixtures/battle-hud/hud-3911.rgb"),
                [4, 4, 2],
            ),
            (
                include_bytes!("../../../fixtures/battle-hud/hud-3439.rgb"),
                [5, 5, 0],
            ),
            (
                include_bytes!("../../../fixtures/battle-hud/hud-3011.rgb"),
                [3, 6, 1],
            ),
            (
                include_bytes!("../../../fixtures/battle-hud/hud-live-3635.rgb"),
                [5, 2, 2],
            ),
        ];
        for (rgb, expected) in fixtures {
            let pixels = bgra(rgb);
            let strip = fixture_strip(&pixels);
            let reading = read(&strip).expect("fixture HUD");
            assert_eq!(strip.objective_counts(reading), Some(expected));
        }
    }

    #[test]
    fn reads_the_compact_deployment_holdout_and_rejects_missing_or_changed_evidence() {
        // Exact second JPEG pixels in the timer, score, and marker regions;
        // the rest of the 126×68 crop is zeroed.
        let crop =
            include_bytes!("../../../fixtures/battle-hud/hud-compact-deployment-holdout.rgb");
        let (width, height, rows, crop_width) = (1024, 576, 68, 126);
        let mut pixels = vec![0; width * rows * 4];
        for (y, row) in crop.chunks_exact(crop_width * 3).enumerate() {
            for (x, p) in row.chunks_exact(3).enumerate() {
                let at = 4 * (y * width + 449 + x);
                pixels[at..at + 4].copy_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        let read = |pixels: &[u8]| read_client(width, rows, height, pixels);
        assert_eq!(
            read(&pixels),
            Some((
                Reading {
                    remaining: 2700,
                    own: side(0, 0, 0),
                    enemy: side(0, 0, 0)
                },
                Some([0, 0, 9])
            ))
        );
        let (_, counts) = read(&pixels).expect("deployment HUD");
        let map = crate::battle::ownership::Map::decode(include_bytes!(
            "../../../public/replay-maps/klaipeda/map.json"
        ))
        .expect("bundled map");
        let counts = counts.expect("complete row");
        let states = map.resolve(counts, Some("matchmaking"), None);
        assert_eq!(states.len(), 9);
        assert!(
            states
                .values()
                .all(|&state| state == ObjectiveState::Neutral)
        );
        assert!(map.resolve(counts, Some("1v1"), None).is_empty());

        // A changed timer digit, a stroke across a score zero, same-color boxes,
        // and a missing marker must each reject the fallback.
        for (x0, y0, x1, y1, value) in [
            (520, 2, 527, 11, [80, 80, 80, 255]),
            (464, 36, 466, 37, [210, 210, 210, 255]),
            (548, 33, 554, 50, [150, 110, 75, 255]),
            (509, 59, 515, 65, [90, 90, 90, 255]),
        ] {
            let mut altered = pixels.clone();
            for y in y0..y1 {
                for x in x0..x1 {
                    let at = 4 * (y * width + x);
                    altered[at..at + 4].copy_from_slice(&value);
                }
            }
            assert_eq!(read(&altered), None, "mutation at ({x0}, {y0})");
        }
    }

    #[test]
    fn accepts_width_scaled_widescreen_hud_only_with_a_complete_row() {
        let source = include_bytes!("../../../fixtures/battle-hud/hud-4206-dark.rgb");
        let (width, height) = (1920, 1080);
        let scale = width as f32 / BASE_WIDTH;
        let rows = (BASE_ROWS * scale).ceil() as usize;
        let mut pixels = vec![0; width * rows * 4];
        for y in 0..rows {
            for x in (1040.0 * scale) as usize..(1520.0 * scale) as usize {
                let old_x = (x as f32 / scale).round() as usize - 1040;
                let old_y = (y as f32 / scale).round() as usize;
                let rgb = 3 * (old_y * FIXTURE_WIDTH + old_x);
                let out = 4 * (y * width + x);
                pixels[out..out + 4].copy_from_slice(&[
                    source[rgb + 2],
                    source[rgb + 1],
                    source[rgb],
                    255,
                ]);
            }
        }
        let (reading, counts) =
            read_client(width, rows, height, &pixels).expect("width-scaled HUD");
        assert_eq!(reading, read_fixture(source).expect("original HUD"));
        assert_eq!(counts, Some([1, 2, 7]));
        pixels[(146.0 * scale) as usize * width * 4..].fill(0);
        assert_eq!(read_client(width, rows, height, &pixels), None);
    }

    #[test]
    fn uniform_rows_require_visible_markers() {
        use ObjectiveState::{Ally, Enemy, Neutral};

        let original = include_bytes!("../../../fixtures/battle-hud/hud-4206-dark.rgb");
        let reading = read_fixture(original).expect("fixture HUD");
        for (state, rgb) in [
            (Ally, [0, 255, 255]),
            (Enemy, [255, 48, 52]),
            (Neutral, [255; 3]),
        ] {
            let mut frame = original.to_vec();
            for y in 144..165 {
                for x in 0..FIXTURE_WIDTH {
                    let at = (y * FIXTURE_WIDTH + x) * 3;
                    frame[at..at + 3].fill(40);
                }
            }
            let strip = fixture_strip(&bgra(&frame)).objective_counts(reading);
            assert_eq!(strip, None);
            for center in [213, 240, 267] {
                for y in 147..163 {
                    for x in center - 8..center + 8 {
                        let at = (y * FIXTURE_WIDTH + x) * 3;
                        frame[at..at + 3].copy_from_slice(&rgb);
                    }
                }
            }
            let pixels = bgra(&frame);
            let strip = fixture_strip(&pixels);
            let reading = read(&strip).expect("score HUD");
            let mut expected = [0; 3];
            expected[state.index()] = 3;
            assert_eq!(strip.objective_counts(reading), Some(expected));
        }
    }

    #[test]
    fn a_picture_without_the_hud_gives_nothing() {
        let sky = vec![200u8; FIXTURE_WIDTH * FIXTURE_HEIGHT * 3];
        assert_eq!(read_fixture(&sky), None);
        // 把左侧数字框的底色改成红色：两边同色，不是计分 HUD。
        let mut frame = include_bytes!("../../../fixtures/battle-hud/hud-3911.rgb").to_vec();
        for y in 78..134 {
            for x in 1126..1200 {
                let at = (y * FIXTURE_WIDTH + (x - 1040)) * 3;
                frame.swap(at, at + 2);
            }
        }
        assert_eq!(read_fixture(&frame), None);
    }
}
