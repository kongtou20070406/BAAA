//! 从游戏窗口顶部的画面里读出计分 HUD 上的数字。
//!
//! 版面按 2560×1600 标定：计时在顶部正中，下面两行各有左右两个带底色的数字框（上行占点分，
//! 下行本阶段击杀值），再下面一排点位标记。其它分辨率按客户区高度等比换算，没有在实机上验证过。
//! 数字用内置模板逐个比对；任何一处读不出来就整体放弃，由调用方当作“HUD 不在画面上”。

use std::sync::OnceLock;

use serde::Deserialize;

use super::model::{Reading, SideReading};

/// 标定分辨率下需要的画面行数（客户区顶部）。
pub const BASE_ROWS: f32 = 172.0;
pub const BASE_HEIGHT: f32 = 1600.0;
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

    /// 点位标记：青色方块属于蓝方，红色菱形属于红方。返回（蓝方点数，红方点数）。
    fn zones(&self) -> (u8, u8) {
        let y = self.y(154.0);
        let (min_width, max_width) = (
            (12.0 * self.scale) as i32,
            (22.0 * self.scale).ceil() as i32,
        );
        let cyan = |(r, g, b): (u8, u8, u8)| r < 90 && g > 215 && b > 215;
        // HUD 是半透明的：背景暗时红色更深。
        let red = |(r, g, b): (u8, u8, u8)| r > 200 && g < 140 && b < 160 && r - g > 90;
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
    let (blue_zones, red_zones) = strip.zones();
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

#[cfg(test)]
mod tests {
    use super::*;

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
        read(&Strip {
            width: FIXTURE_WIDTH,
            height: FIXTURE_HEIGHT,
            bgra: &pixels,
            center_x: BASE_CENTER - FIXTURE_LEFT,
            scale: 1.0,
        })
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
