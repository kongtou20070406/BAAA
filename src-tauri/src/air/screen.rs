//! 从游戏画面上读己方在场的战机：右下角每架在场飞机一张小卡（机名、燃油条、血条，返航时有黄色箭头），
//! 以及左侧“战机”页签里各张卡的名字（用来认小卡上的机名）。
//!
//! 位置按 2560×1600 标定，小卡贴着画面右下角、页签贴着左上角，其它分辨率按高度等比换算。
//! 只看画面，不读写游戏进程。

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// 游戏客户区的一帧，自上而下，每像素 BGRA 四字节。
pub struct Frame<'a> {
    pub width: usize,
    pub height: usize,
    pub bgra: &'a [u8],
}

/// 归一化后的机名字形：固定高度的黑白点阵。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Glyphs {
    width: usize,
    bits: Vec<bool>,
}

/// 左侧“战机”页签里单张卡片的读取结果。
#[derive(Debug, Clone, PartialEq)]
pub struct TabCard {
    pub name: Option<Glyphs>,
    /// 鼠标悬停/选中时整张卡片会变橙黄，此时跳过冷却校准。
    pub hovered: bool,
    /// 看到橙色 `+1` 时，旁边黄色冷却扇形饼图的进度（0.0..=1.0）；没有 `+1` 时为 `None`。
    pub cooling_pie: Option<f32>,
}

/// 画面 3D 战场区域里检测到的敌方固定翼空中标记。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnemyAirScan {
    /// 识别到的敌方空中盾牌标记数量（排除青/蓝/绿友方色）。
    pub spotted: u32,
    /// 其中出现红色受损填充的敌方空中盾牌数量。
    pub damaged: u32,
}

const GLYPH_H: usize = 12;
const GLYPH_MAX_W: usize = 120;

/// 右下角的一张小卡。
#[derive(Debug, Clone, PartialEq)]
pub struct Airborne {
    /// 从右往左数第几张。
    pub slot: usize,
    pub name: Glyphs,
    /// 血量比例，0 到 1。
    pub hp: f32,
    pub fuel: f32,
    /// 已经下令返航（或燃油见底自动返航）。
    pub returning: bool,
}

const BASE_H: f32 = 1600.0;
/// 第一张小卡血条的左、右缘到画面右缘的距离，上、下缘到画面下缘的距离。
const HP_LEFT: f32 = 172.0;
const HP_RIGHT: f32 = 39.0;
const HP_TOP: f32 = 353.0;
const HP_BOTTOM: f32 = 344.0;
/// 相邻两张小卡的间距。
const PITCH: f32 = 173.0;
const MAX_SLOTS: usize = 8;

impl Frame<'_> {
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

    fn scale(&self) -> f32 {
        self.height as f32 / BASE_H
    }

    fn level(&self, x: i32, y: i32) -> u8 {
        let (r, g, b) = self.rgb(x, y);
        r.min(g).min(b)
    }

    /// 把一块区域里的亮色文字取出来，裁到紧贴的外框，缩放到固定高度。没有文字时返回 `None`。
    fn glyphs(&self, (x0, y0, x1, y1): (i32, i32, i32, i32), white: u8) -> Option<Glyphs> {
        let lit = |x: i32, y: i32| self.level(x, y) >= white;
        // 文字所在的行、列都有不少亮点；背景里零星的亮点（雪地、灯光）只占一两个像素，不能让它们撑大外框。
        let rows: Vec<usize> = (y0..y1)
            .map(|y| (x0..x1).filter(|&x| lit(x, y)).count())
            .collect();
        let busiest = rows.iter().copied().max().unwrap_or(0);
        if busiest < 8 {
            return None;
        }
        let solid = |count: usize| count * 5 >= busiest;
        let top = y0 + rows.iter().position(|&c| solid(c))? as i32;
        let bottom = y0 + rows.iter().rposition(|&c| solid(c))? as i32;
        let cols: Vec<usize> = (x0..x1)
            .map(|x| (top..=bottom).filter(|&y| lit(x, y)).count())
            .collect();
        let left = x0 + cols.iter().position(|&c| c >= 2)? as i32;
        let right = x0 + cols.iter().rposition(|&c| c >= 2)? as i32;
        if bottom - top < 5 || right - left < 8 {
            return None;
        }
        let (w, h) = ((right - left + 1) as f32, (bottom - top + 1) as f32);
        let width = ((w * GLYPH_H as f32 / h).round() as usize).clamp(1, GLYPH_MAX_W);
        let mut bits = Vec::with_capacity(width * GLYPH_H);
        for j in 0..GLYPH_H {
            for i in 0..width {
                let x = left + ((i as f32 + 0.5) * w / width as f32) as i32;
                let y = top + ((j as f32 + 0.5) * h / GLYPH_H as f32) as i32;
                bits.push(lit(x, y));
            }
        }
        Some(Glyphs { width, bits })
    }
}

impl Glyphs {
    #[cfg(test)]
    fn picture(&self) -> String {
        let mut out = String::new();
        for row in self.bits.chunks(self.width) {
            out.extend(row.iter().map(|&b| if b { '#' } else { '.' }));
            out.push(char::from(10u8));
        }
        out
    }

    /// 两个机名有多像，0 到 1。宽度差得多的直接算不像。
    pub fn similarity(&self, other: &Glyphs) -> f32 {
        let (narrow, wide) = if self.width <= other.width {
            (self, other)
        } else {
            (other, self)
        };
        if (wide.width - narrow.width) as f32 > 0.12 * wide.width as f32 + 1.0 {
            return 0.0;
        }
        // 把窄的按比例对到宽的上面逐点比较。
        let (mut same, mut any) = (0u32, 0u32);
        for j in 0..GLYPH_H {
            for i in 0..wide.width {
                let a = wide.bits[j * wide.width + i];
                let k = (i * narrow.width / wide.width).min(narrow.width - 1);
                let b = narrow.bits[j * narrow.width + k];
                if a || b {
                    any += 1;
                    same += u32::from(a && b);
                }
            }
        }
        if any == 0 {
            0.0
        } else {
            same as f32 / any as f32
        }
    }
}

/// 机名与样本至少这么像、并且比别的卡高出一截，才算认出来。
const NAME_MATCH: f32 = 0.45;
const NAME_MARGIN: f32 = 0.08;
/// 每张卡最多留这么多份字形样本（底色不同，取到的字形略有出入）。
const SAMPLES: usize = 4;

/// 从“战机”页签学到的各张卡的机名字形，按卡组里的顺序。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NameBook {
    cards: Vec<Vec<Glyphs>>,
    /// 上一次看到的页签：连续两次读到一样的字形才收下第一份样本，免得一帧花屏定了终身。
    last: Vec<Option<Glyphs>>,
}

impl NameBook {
    pub fn is_empty(&self) -> bool {
        self.cards.iter().all(Vec::is_empty)
    }

    /// 用本地持久化缓存按 `unit_id` 预填充当前卡组的字形，消除开局冷启动。
    pub fn preload(&mut self, unit_ids: &[i64], cache: &BTreeMap<i64, Vec<Glyphs>>) -> usize {
        self.cards.clear();
        self.last.clear();
        let mut loaded = 0usize;
        for &id in unit_ids {
            let samples = cache
                .get(&id)
                .map(|v| v.iter().take(SAMPLES).cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            if !samples.is_empty() {
                loaded += 1;
            }
            self.cards.push(samples);
        }
        loaded
    }

    /// 把学到的样本合并回持久化缓存。有新增时返回 `true`。
    pub fn export_to(&self, unit_ids: &[i64], cache: &mut BTreeMap<i64, Vec<Glyphs>>) -> bool {
        let mut changed = false;
        for (&id, samples) in unit_ids.iter().zip(&self.cards) {
            if samples.is_empty() {
                continue;
            }
            let entry = cache.entry(id).or_default();
            for sample in samples {
                let duplicate = entry.iter().any(|s| s.similarity(sample) >= 0.92);
                if !duplicate && entry.len() < SAMPLES {
                    entry.push(sample.clone());
                    changed = true;
                }
            }
        }
        changed
    }

    /// 页签里从上到下的卡名。张数与卡组里的战机卡不一致时不学。有新样本时返回 `true`。
    pub fn learn(&mut self, tab: Vec<Option<Glyphs>>, cards: usize) -> bool {
        if tab.len() != cards {
            return false;
        }
        self.cards.resize(cards, Vec::new());
        let mut learned = false;
        for (index, name) in tab.iter().enumerate() {
            let Some(name) = name else { continue };
            let samples = &mut self.cards[index];
            let best = samples
                .iter()
                .map(|s| s.similarity(name))
                .fold(0.0f32, f32::max);
            let confirmed = self
                .last
                .get(index)
                .and_then(Option::as_ref)
                .is_some_and(|before| before.similarity(name) >= 0.7);
            // 第一份样本要连续两帧一致；之后只收与已有样本相近、又不完全相同的。
            let wanted = if samples.is_empty() {
                confirmed
            } else {
                (0.6..0.92).contains(&best) && confirmed && samples.len() < SAMPLES
            };
            if wanted {
                samples.push(name.clone());
                learned = true;
            }
        }
        self.last = tab;
        learned
    }

    /// 这个机名是第几张卡；没把握时返回 `None`。
    pub fn identify(&self, name: &Glyphs) -> Option<usize> {
        let mut scores: Vec<(usize, f32)> = self
            .cards
            .iter()
            .enumerate()
            .filter(|(_, samples)| !samples.is_empty())
            .map(|(i, samples)| {
                (
                    i,
                    samples
                        .iter()
                        .map(|s| s.similarity(name))
                        .fold(0.0f32, f32::max),
                )
            })
            .collect();
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        match scores.as_slice() {
            [(best, score), rest @ ..]
                if *score >= NAME_MATCH
                    && rest
                        .first()
                        .is_none_or(|(_, next)| score - next >= NAME_MARGIN) =>
            {
                Some(*best)
            }
            _ => None,
        }
    }
}

/// 右下角在场的己方战机，从右往左。血条的白色部分从左缘起算，所以哪怕只剩一点血也认得出这张卡。
pub fn airborne(frame: &Frame<'_>) -> Vec<Airborne> {
    let s = frame.scale();
    let (w, h) = (frame.width as f32, frame.height as f32);
    let px = |v: f32| (v * s).round() as i32;
    let mut out = Vec::new();
    for slot in 0..MAX_SLOTS {
        let shift = PITCH * slot as f32;
        let left = (w - (HP_LEFT + shift) * s).round() as i32;
        let right = (w - (HP_RIGHT + shift) * s).round() as i32;
        let (top, bottom) = (
            (h - HP_TOP * s).round() as i32,
            (h - HP_BOTTOM * s).round() as i32,
        );
        if left < 0 {
            break;
        }
        let mid = (top + bottom) / 2;
        // 血条：从左缘起连续的白色。
        let mut filled = 0;
        while left + filled <= right && frame.level(left + filled, mid) >= 225 {
            filled += 1;
        }
        // 卡片两侧的白色刻度框：左框在血条左缘外侧，右框在右缘外侧。
        let bracket = |x: i32| {
            (px(-150.0)..px(-30.0))
                .step_by(2)
                .filter(|dy| frame.level(x, top + dy) >= 215)
                .count()
        };
        let framed = bracket(left - px(8.0)) >= 4 || bracket(right + px(7.0)) >= 4;
        // 燃油条：血条上方一条红黄绿渐变。
        let fuel_y = top - px(11.0);
        let fuel_full = (right - px(8.0)) - (left + px(4.0));
        let fuel = (left + px(4.0)..right - px(8.0))
            .filter(|&x| {
                let (r, g, b) = frame.rgb(x, fuel_y);
                r.max(g).max(b) - r.min(g).min(b) > 110
            })
            .count();
        if filled < 3 || !(framed || fuel >= 3) {
            // 这一格没有卡：更左边也不会有。
            break;
        }
        let name = frame.glyphs(
            (
                left + px(10.0),
                top - px(138.0),
                right - px(10.0),
                top - px(102.0),
            ),
            215,
        );
        let Some(name) = name else {
            break;
        };
        // 返航箭头：卡片左上角一块黄色。
        let mut yellow = 0;
        for y in (top - px(98.0)..top - px(72.0)).step_by(2) {
            for x in (left + px(8.0)..left + px(34.0)).step_by(2) {
                let (r, g, b) = frame.rgb(x, y);
                if r > 215 && g > 150 && b < 80 {
                    yellow += 1;
                }
            }
        }
        out.push(Airborne {
            slot,
            name,
            hp: (filled as f32 / (right - left + 1) as f32).clamp(0.0, 1.0),
            fuel: (fuel as f32 / fuel_full.max(1) as f32).clamp(0.0, 1.0),
            returning: yellow >= 8,
        });
    }
    out
}

/// “战机”页签打开时，从上到下读取每张卡的名字、悬停状态与 `+1` 冷却饼图进度；页签没打开时返回 `None`。
/// 卡的顺序就是卡组文件里战机卡的顺序。
pub fn fighter_tab(frame: &Frame<'_>) -> Option<Vec<TabCard>> {
    let s = frame.scale();
    let px = |v: f32| (v * s).round() as i32;
    // 选中的页签是一块橙黄色；“战机”是第六个。
    let (r, g, b) = frame.rgb(px(40.0), px(497.0));
    if !(r > 200 && g > 130 && b < 90) {
        return None;
    }
    let mut cards = Vec::new();
    for row in 0..8 {
        let y = 125.5 * row as f32;
        let name = frame.glyphs((px(196.0), px(112.0 + y), px(358.0), px(138.0 + y)), 205);
        let step_x = (6.0 * s).round().max(1.0) as usize;
        let step_y = (4.0 * s).round().max(1.0) as usize;
        let (mut hov, mut tot) = (0u32, 0u32);
        for yy in (px(35.0 + y)..px(105.0 + y)).step_by(step_y) {
            for xx in (px(215.0)..px(345.0)).step_by(step_x) {
                let (cr, cg, cb) = frame.rgb(xx, yy);
                tot += 1;
                if cr > 185 && cg > 110 && cb < 85 {
                    hov += 1;
                }
            }
        }
        let hovered = tot > 0 && (hov as f32 / tot as f32) > 0.45;
        let cooling_pie = if hovered {
            None
        } else {
            measure_tab_pie(frame, y, s)
        };
        cards.push(TabCard {
            name,
            hovered,
            cooling_pie,
        });
    }
    while cards
        .last()
        .is_some_and(|c| c.name.is_none() && c.cooling_pie.is_none() && !c.hovered)
    {
        cards.pop();
    }
    (!cards.is_empty()).then_some(cards)
}

fn measure_tab_pie(frame: &Frame<'_>, y_base: f32, s: f32) -> Option<f32> {
    let px = |v: f32| (v * s).round() as i32;
    let mut orange = 0u32;
    for yy in px(48.0 + y_base)..px(66.0 + y_base) {
        for xx in px(210.0)..px(232.0) {
            let (r, g, b) = frame.rgb(xx, yy);
            if r > 175 && (70..=180).contains(&g) && b < 80 {
                orange += 1;
            }
        }
    }
    let min_orange = (10.0 * s * s).round().max(4.0) as u32;
    if orange < min_orange {
        return None;
    }
    let cx = 253.5 * s;
    let cy = (57.5 + y_base) * s;
    let r_pie = 6.5 * s;
    let mut filled = [false; 36];
    for (k, slot) in filled.iter_mut().enumerate() {
        let theta = (k as f32 + 0.5) * std::f32::consts::TAU / 36.0;
        let (sin_t, cos_t) = theta.sin_cos();
        for rf in [0.45f32, 0.78f32] {
            let xx = (cx + sin_t * r_pie * rf).round() as i32;
            let yy = (cy - cos_t * r_pie * rf).round() as i32;
            let (r, g, b) = frame.rgb(xx, yy);
            if r > 175 && g > 120 && b < 95 && r.saturating_sub(b) > 85 {
                *slot = true;
                break;
            }
        }
    }
    let mut sweep = 0u32;
    for k in 0..36 {
        if filled[k] {
            sweep = (k + 1) as u32;
        } else if k + 1 < 36 && filled[k + 1] {
            continue;
        } else {
            break;
        }
    }
    Some((sweep as f32 / 36.0).clamp(0.0, 1.0))
}

/// 轻量扫描 3D 战场空域中的敌方空中盾牌标记（暗色/红渐变的下尖盾牌 + 高亮非友方色机影 + 右侧高度/雷达小圆标）。
pub fn enemy_air_markers(frame: &Frame<'_>) -> EnemyAirScan {
    let s = frame.scale();
    if s <= 0.0 || frame.width < 640 || frame.height < 360 {
        return EnemyAirScan::default();
    }
    let x0 = (frame.width as f32 * 0.16).round() as i32;
    let x1 = (frame.width as f32 * 0.89).round() as i32;
    let y0 = (frame.height as f32 * 0.12).round() as i32;
    let y1 = (frame.height as f32 * 0.76).round() as i32;
    let step = (6.0 * s).round().max(3.0) as usize;
    let dx_half = (32.0 * s).round() as i32;
    let dy_half = (20.0 * s).round() as i32;
    let min_sep = (56.0 * s).round() as i32;

    let is_enemy_bright = |(r, g, b): (u8, u8, u8)| -> bool {
        let yellow = r > 205 && g > 195 && b < 80;
        let red = r > 205 && g < 85 && b < 85;
        let magenta = r > 185 && g < 90 && b > 155;
        let orange = r > 215 && (95..=170).contains(&g) && b < 70;
        yellow || red || magenta || orange
    };
    let is_dark_shield = |(r, g, b): (u8, u8, u8)| -> bool { r < 55 && g < 55 && b < 60 };
    let is_red_damage = |(r, g, b): (u8, u8, u8)| -> bool {
        r > 175 && g < 55 && b < 55 && r.saturating_sub(g) > 130
    };

    let mut centers: Vec<(i32, i32, bool)> = Vec::new();
    for y in (y0..y1).step_by(step) {
        for x in (x0..x1).step_by(step) {
            let p = frame.rgb(x, y);
            if !is_enemy_bright(p) {
                continue;
            }
            if centers
                .iter()
                .any(|&(cx, cy, _)| (cx - x).abs() < min_sep && (cy - y).abs() < min_sep)
            {
                continue;
            }
            let (mut dark, mut bright, mut red_dmg, mut total) = (0u32, 0u32, 0u32, 0u32);
            let inner_step = (4.0 * s).round().max(2.0) as usize;
            for yy in ((y - dy_half).max(y0)..=(y + dy_half).min(y1)).step_by(inner_step) {
                for xx in ((x - dx_half).max(x0)..=(x + dx_half).min(x1)).step_by(inner_step) {
                    let q = frame.rgb(xx, yy);
                    total += 1;
                    if is_dark_shield(q) {
                        dark += 1;
                    } else if is_red_damage(q) {
                        red_dmg += 1;
                    }
                    if is_enemy_bright(q) {
                        bright += 1;
                    }
                }
            }
            if total == 0 {
                continue;
            }
            let bg_ratio = (dark + red_dmg) as f32 / total as f32;
            let fg_ratio = bright as f32 / total as f32;
            if !(0.22..=0.78).contains(&bg_ratio) || !(0.08..=0.55).contains(&fg_ratio) {
                continue;
            }
            let mut side_badge = 0u32;
            for yy in ((y - dy_half).max(y0)..=(y + dy_half).min(y1)).step_by(inner_step) {
                for xx in ((x + (28.0 * s) as i32).min(x1)..=(x + (56.0 * s) as i32).min(x1))
                    .step_by(inner_step)
                {
                    let (r, g, b) = frame.rgb(xx, yy);
                    let yellow_dot = r > 200 && g > 175 && b < 85;
                    let white_dot = r > 215 && g > 215 && b > 215;
                    let red_dot = r > 195 && g < 70 && b < 70;
                    if yellow_dot || white_dot || red_dot {
                        side_badge += 1;
                    }
                }
            }
            if side_badge >= 3 {
                let damaged = red_dmg as f32 / total as f32 >= 0.14;
                centers.push((x, y, damaged));
                if centers.len() >= 12 {
                    break;
                }
            }
        }
        if centers.len() >= 12 {
            break;
        }
    }
    EnemyAirScan {
        spotted: centers.len() as u32,
        damaged: centers.iter().filter(|&&(_, _, d)| d).count() as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(columns: &[&str]) -> Glyphs {
        // 每个字符串是一行，'#' 为亮点
        let width = columns[0].len();
        let mut bits = vec![false; width * GLYPH_H];
        for (j, row) in columns.iter().enumerate() {
            for (i, c) in row.chars().enumerate() {
                bits[j * width + i] = c == '#';
            }
        }
        Glyphs { width, bits }
    }

    #[test]
    fn names_match_themselves_and_not_words_of_another_length() {
        let a = word(&[
            "#..#..##", "#..#.#..", "####.#..", "#..#.#..", "#..#..##", "........", "........",
            "........", "........", "........", "........", "........",
        ]);
        let mut shifted = a.clone();
        shifted.bits[3] = true;
        assert!(a.similarity(&a) > 0.99);
        assert!(a.similarity(&shifted) > 0.9);
        let long = Glyphs {
            width: 20,
            bits: vec![true; 20 * GLYPH_H],
        };
        assert_eq!(a.similarity(&long), 0.0);
    }

    #[test]
    fn an_empty_picture_has_no_planes_and_no_tab() {
        let bgra = vec![0u8; 640 * 400 * 4];
        let frame = Frame {
            width: 640,
            height: 400,
            bgra: &bgra,
        };
        assert!(airborne(&frame).is_empty());
        assert!(fighter_tab(&frame).is_none());
    }

    /// 本机录下的对局画面（不进仓库）：逐帧打印读到的内容，用来对照回放核对。
    #[test]
    #[ignore]
    fn read_recorded_frames() {
        let dir = std::env::var("BAX_FRAMES").expect("BAX_FRAMES");
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .expect("目录")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "bgra"))
            .collect();
        names.sort();
        let mut templates: Vec<Option<Glyphs>> = Vec::new();
        let mut last = String::new();
        for path in names {
            let bytes = std::fs::read(&path).expect("帧");
            let width = u32::from_le_bytes(bytes[0..4].try_into().expect("头")) as usize;
            let height = u32::from_le_bytes(bytes[4..8].try_into().expect("头")) as usize;
            let frame = Frame {
                width,
                height,
                bgra: &bytes[8..],
            };
            if let Some(tab) = fighter_tab(&frame)
                && tab.len() >= templates.len()
            {
                let names: Vec<Option<Glyphs>> = tab.into_iter().map(|c| c.name).collect();
                if templates.is_empty() {
                    for t in names.iter().flatten() {
                        println!("{}", t.picture());
                    }
                }
                templates = names;
            }
            if std::env::var("BAX_DUMP").is_ok() {
                for plane in airborne(&frame) {
                    println!("{}", plane.name.picture());
                }
            }
            let seen: Vec<String> = airborne(&frame)
                .iter()
                .map(|plane| {
                    let best = templates
                        .iter()
                        .enumerate()
                        .filter_map(|(i, t)| Some((i, t.as_ref()?.similarity(&plane.name))))
                        .max_by(|a, b| a.1.total_cmp(&b.1));
                    format!(
                        "[{} card {:?} hp {:.0}% fuel {:.0}%{}]",
                        plane.slot,
                        best.map(|(i, score)| format!("{i}:{score:.2}")),
                        plane.hp * 100.0,
                        plane.fuel * 100.0,
                        if plane.returning { " RTB" } else { "" }
                    )
                })
                .collect();
            let line = format!("tab {} | {}", templates.len(), seen.join(" "));
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
            if line != last {
                println!("{} {line}", stem.unwrap_or_default());
                last = line;
            }
        }
    }
    /// 本机录下的一整局画面（不进仓库）：把画面识别、计分 HUD 和跟踪器串起来跑一遍，
    /// 打印自动记下的每一条计时，用来对照回放核对。帧文件名里是时分秒。
    #[test]
    #[ignore]
    fn replay_a_recorded_match() {
        use crate::air::tracker::{Sighted, Tracker};
        use crate::air::{deck, own_planes};
        use crate::battle::hud;

        let dir = std::env::var("BAX_FRAMES").expect("BAX_FRAMES");
        let name = std::env::var("BAX_DECK").expect("BAX_DECK");
        let cards =
            deck::read_aircraft(&deck::decks_dir().expect("卡组目录"), &name).expect("卡组");
        let own = own_planes(&cards);
        let labels: Vec<String> = own.iter().map(|(l, _)| l.name.clone()).collect();
        let mut tracker = Tracker::default();
        tracker.begin_match("recorded");
        tracker.set_own(own);
        let mut paths: Vec<_> = std::fs::read_dir(&dir)
            .expect("目录")
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|x| x == "bgra"))
            .collect();
        paths.sort();
        let mut book = NameBook::default();
        let mut previous: Option<crate::battle::model::Reading> = None;
        let mut printed = 0;
        let mut airborne_before = String::new();
        for path in paths {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let clock: u64 = stem.trim_start_matches("full-").parse().unwrap_or(0);
            let now = ((clock / 10_000) * 3600 + (clock / 100 % 100) * 60 + clock % 100) * 1000;
            let bytes = std::fs::read(&path).expect("帧");
            let width = u32::from_le_bytes(bytes[0..4].try_into().expect("头")) as usize;
            let height = u32::from_le_bytes(bytes[4..8].try_into().expect("头")) as usize;
            let bgra = &bytes[8..];
            let top = (hud::BASE_ROWS * height as f32 / hud::BASE_HEIGHT).ceil() as usize;
            let Some(reading) = hud::read(&hud::Strip {
                width,
                height: top,
                bgra: &bgra[..width * top * 4],
                center_x: width as f32 / 2.0,
                scale: height as f32 / hud::BASE_HEIGHT,
            }) else {
                continue;
            };
            if let Some(before) = previous {
                let losses = reading.enemy.destroyed - before.enemy.destroyed;
                if losses > 0 && reading.remaining / 900 == before.remaining / 900 {
                    tracker.own_destroyed(losses, now);
                }
            }
            previous = Some(reading);
            let frame = Frame {
                width,
                height,
                bgra,
            };
            if let Some(tab) = fighter_tab(&frame) {
                let names: Vec<Option<Glyphs>> = tab.iter().map(|c| c.name.clone()).collect();
                book.learn(names, labels.len());
                tracker.calibrate_from_tab(&tab, now);
            }
            if book.is_empty() {
                continue;
            }
            let planes = airborne(&frame);
            let seen: Vec<Sighted> = planes
                .iter()
                .map(|plane| {
                    let card = book.identify(&plane.name);
                    if card.is_none() && std::env::var("BAX_DUMP").is_ok() {
                        println!("{stem} unsure");
                        println!("{}", plane.name.picture());
                    }
                    Sighted {
                        card,
                        hp: plane.hp,
                        fuel: plane.fuel,
                        returning: plane.returning,
                    }
                })
                .collect();
            let now_air: String = seen
                .iter()
                .map(|s| match s.card {
                    Some(i) => format!("{} {:.0}% ", labels[i], s.hp * 100.0),
                    None => "? ".to_owned(),
                })
                .collect();
            let names_only = |text: &str| -> String {
                text.split(' ')
                    .filter(|w| !w.ends_with('%'))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            if names_only(&now_air) != names_only(&airborne_before) {
                println!("{stem} in the air: {now_air}");
            }
            airborne_before = now_air;
            for left in tracker.observe_air(&seen, now) {
                println!(
                    "{stem} LEFT {} {:?} lost {}% after {}s rtb {}",
                    labels[left.card],
                    left.reason,
                    left.lost_hp,
                    left.airborne_ms / 1000,
                    left.was_returning
                );
            }
            let timers: Vec<String> = tracker
                .view()
                .iter()
                .flat_map(|card| {
                    card.timers.iter().map(move |t| {
                        format!(
                            "{} {:?} wait {}s",
                            card.loadout.name,
                            t.reason,
                            (t.ready_at - t.started_at) / 1000
                        )
                    })
                })
                .collect();
            if timers.len() != printed {
                println!("{stem} TIMERS {}", timers.join(" | "));
                printed = timers.len();
            }
        }
    }
}
