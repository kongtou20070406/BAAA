//! 回放场景：把回放压缩包（格式 1）里的对局模型和数据流整理成回放查看器逐帧取样用的结构，
//! 即前端 `src/replay/scene.ts` 的 `SceneFile`。只读文件、不做网络请求。
//!
//! 移植自 BAX 的 `tools/replay-maps/export_match.py`（已删除），该脚本移植自 BriefingAtlas-Replay 设计预览
//! （`preview/src/replay_wire.py`、`full_match.py`，见 NOTICE.md）。独立查看器 BA-Replay 另有一份
//! TypeScript 实现（`src/import/`），两边改动时一起改。
//!
//! 场景坐标为 (Unity X, Unity Y, −Unity Z)，与地图资源一致；时间为开战（FightStatistic.StartTime）后的秒数，
//! 按出生记录逐场对齐回放流的时钟。
use bax_core::MatchId;
use bax_core::report::UnitClass;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;
use zip::ZipArchive;

use bax_batrace::client::replay::MAX_ARCHIVE_BYTES;

mod status;
pub use status::UnitStatusTrack;

// ---------------------------------------------------------------- 输出

/// 一场对局的回放场景。
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReplaySceneFile {
    #[cfg_attr(feature = "ts", ts(type = "1"))]
    pub format: u8,
    #[serde(rename = "match")]
    #[cfg_attr(feature = "ts", ts(rename = "match"))]
    pub match_id: MatchId,
    pub client: String,
    /// 游戏里的场景名（mapSceneName），前端按它找地图资源。
    pub map: Option<String>,
    pub map_name: String,
    pub duration: f64,
    pub winner: Option<SceneSide>,
    pub players: Vec<ScenePlayer>,
    pub units: Vec<SceneUnit>,
    pub missiles: Vec<SceneMissile>,
    /// [时间, 射手, 弹药, 目标单位或 0, 目标点 x, y, z（可无）]
    pub shots: Vec<Vec<f64>>,
    pub ammo: BTreeMap<String, SceneAmmo>,
    /// [时间, 击毁者（未知为 0）, 被击毁者]
    pub deaths: Vec<(f64, i64, i64)>,
    pub control: Vec<SceneControl>,
    /// 这局启用的目标区个数，前端据此挑开局布局。
    pub zone_count: Option<i64>,
    // [开战后的秒数, 游戏建筑编号]
    pub building_destructions: Vec<(f64, i32)>,
    pub supplies: Vec<SceneSupply>,
    pub supply_explosions: Vec<SupplyExplosion>,
    /// 回放流是否包含 0xd1 0x00 实时防空雷达开关遥测；旧版静态场景未设置此字段。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub has_radar_telemetry: Option<bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum SceneSide {
    Alpha,
    Bravo,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ScenePlayer {
    pub id: i64,
    pub name: String,
    pub team: SceneSide,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SceneSupply {
    pub id: i64,
    pub x: f64,
    pub z: f64,
    pub born: f64,
    pub end: Option<f64>,
    pub weight_kg: Vec<(f64, i64)>,
    pub active: Vec<(f64, f64)>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SupplyExplosion {
    pub t: f64,
    pub x: f64,
    pub z: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub air_y: Option<f64>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SceneUnit {
    pub id: i64,
    pub player: i64,
    pub unit: i64,
    pub kind: UnitClass,
    pub name: String,
    pub cost: Option<i64>,
    pub thumbnail: Option<String>,
    /// 徒步单位（单位表 Type 为 2）：可以搭车、进楼。
    pub foot: bool,
    /// 单位表的 Type（2 徒步、4 车辆、8 旋翼、16 固定翼、32 舰船）；表里查不到时为空。
    #[serde(rename = "type")]
    #[cfg_attr(feature = "ts", ts(rename = "type"))]
    pub unit_type: Option<i64>,
    pub role: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub status: Option<UnitStatusTrack>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub options: Option<Vec<i64>>,
    /// 实时防空雷达开关轨迹（[时间, 1|0, ...]；出生默认关闭 0，由 0xd1 0x00 cmd=22 解码）。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub radar: Option<Vec<f64>>,
    pub born: f64,
    pub end: Option<f64>,
    pub death: Option<f64>,
    /// 时间、x、y、z 依次排列。
    pub track: Vec<f64>,
    /// 在载具里的时段：[开始, 结束, 载具]。
    pub carried: Vec<(f64, f64, i64)>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SceneMissile {
    pub id: i64,
    pub player: i64,
    pub ammo: i64,
    pub source: Option<i64>,
    pub target: Option<i64>,
    pub born: f64,
    pub end: Option<f64>,
    pub track: Vec<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum AmmoKind {
    Missile,
    Bomb,
    Indirect,
    Rocket,
    Shell,
    Bullet,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SceneAmmo {
    pub name: String,
    pub kind: AmmoKind,
    pub trajectory: i64,
    pub speed: f64,
    pub aoe: f64,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct SceneControl {
    pub t: f64,
    pub zone: i64,
    pub owner: Option<SceneSide>,
    pub players: Vec<i64>,
}

// ---------------------------------------------------------------- 单位表与弹药表

/// scripts/import-replay-tables.mjs 由 BA-Units 生成。
#[derive(Deserialize)]
struct Tables {
    units: Vec<(i64, i64, i64, i64, i64, String)>,
    ammo: Vec<(i64, AmmoKind, i64, f64, f64, String)>,
}

struct UnitRow {
    unit_type: i64,
    role: i64,
    category: i64,
    slots: i64,
    name: String,
}

struct AmmoRow {
    kind: AmmoKind,
    trajectory: i64,
    speed: f64,
    aoe: f64,
    name: String,
}

static TABLES: LazyLock<(HashMap<i64, UnitRow>, HashMap<i64, AmmoRow>)> = LazyLock::new(|| {
    let tables: Tables =
        serde_json::from_str(include_str!("replay-tables.json")).expect("内置回放单位表");
    let units = tables
        .units
        .into_iter()
        .map(|(id, unit_type, role, category, slots, name)| {
            (
                id,
                UnitRow {
                    unit_type,
                    role,
                    category,
                    slots,
                    name,
                },
            )
        })
        .collect();
    let ammo = tables
        .ammo
        .into_iter()
        .map(|(id, kind, trajectory, speed, aoe, name)| {
            (
                id,
                AmmoRow {
                    kind,
                    trajectory,
                    speed,
                    aoe,
                    name,
                },
            )
        })
        .collect();
    (units, ammo)
});

// ---------------------------------------------------------------- 线格式

/// 类 protobuf 的字段：变长整数或长度前缀的字节串（定长 32、64 位也按字节串保存）。
#[derive(Clone, Copy)]
enum Value<'a> {
    Int(u64),
    Bytes(&'a [u8]),
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

type Wire<T> = Result<T, String>;

impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Reader { data, pos: 0 }
    }

    fn take(&mut self, count: usize) -> Wire<&'a [u8]> {
        let stop = self
            .pos
            .checked_add(count)
            .filter(|&s| s <= self.data.len());
        let stop = stop.ok_or("回放记录不完整")?;
        let view = &self.data[self.pos..stop];
        self.pos = stop;
        Ok(view)
    }

    fn byte(&mut self) -> Wire<u8> {
        Ok(self.take(1)?[0])
    }

    fn varint(&mut self) -> Wire<u64> {
        let mut value = 0u64;
        for shift in (0..70).step_by(7) {
            let byte = self.byte()?;
            if shift < 64 {
                value |= u64::from(byte & 127) << shift;
            }
            if byte < 128 {
                return Ok(value);
            }
        }
        Err("回放里的变长整数过长".into())
    }

    fn signed(&mut self) -> Wire<i64> {
        let value = self.varint()?;
        Ok((value >> 1) as i64 ^ -((value & 1) as i64))
    }

    fn blob(&mut self) -> Wire<&'a [u8]> {
        let size = self.varint()?;
        self.take(usize::try_from(size).map_err(|_| "回放记录长度异常")?)
    }

    fn f32(&mut self) -> Wire<f32> {
        let raw = self.take(4)?;
        Ok(f32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    /// 从当前位置读到末尾的全部字段。
    fn fields(&mut self) -> Wire<Fields<'a>> {
        let mut out = Vec::new();
        while self.pos < self.data.len() {
            let tag = self.varint()?;
            let (number, wire) = (tag >> 3, tag & 7);
            if number == 0 {
                return Err("回放里有无效的字段编号".into());
            }
            let value = match wire {
                0 => Value::Int(self.varint()?),
                2 => Value::Bytes(self.blob()?),
                1 => Value::Bytes(self.take(8)?),
                5 => Value::Bytes(self.take(4)?),
                _ => return Err(format!("回放里有不支持的字段类型 {wire}")),
            };
            out.push((number, value));
        }
        Ok(Fields(out))
    }
}

/// 一条消息的字段；同一编号出现多次时取最后一个。
struct Fields<'a>(Vec<(u64, Value<'a>)>);

impl<'a> Fields<'a> {
    fn parse(data: &'a [u8]) -> Wire<Self> {
        Reader::new(data).fields()
    }

    fn get(&self, number: u64) -> Option<Value<'a>> {
        self.0
            .iter()
            .rev()
            .find(|(n, _)| *n == number)
            .map(|(_, v)| *v)
    }

    fn int(&self, number: u64) -> Option<i64> {
        match self.get(number)? {
            Value::Int(v) => Some(v as i64),
            Value::Bytes(_) => None,
        }
    }

    fn bytes(&self, number: u64) -> Option<&'a [u8]> {
        match self.get(number)? {
            Value::Bytes(b) => Some(b),
            Value::Int(_) => None,
        }
    }

    fn need_int(&self, number: u64) -> Wire<i64> {
        self.int(number)
            .ok_or_else(|| format!("回放记录缺少字段 {number}"))
    }

    fn need_bytes(&self, number: u64) -> Wire<&'a [u8]> {
        self.bytes(number)
            .ok_or_else(|| format!("回放记录缺少字段 {number}"))
    }

    fn f32(&self, number: u64) -> f64 {
        match self.bytes(number) {
            Some(b) if b.len() == 4 => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            _ => 0.0,
        }
    }
}

/// 带 header 字节前缀和两字节长度的数据包。
fn sized_packet(payload: &[u8], header: usize) -> Wire<Reader<'_>> {
    let mut reader = Reader::new(payload);
    reader.take(header)?;
    let size = reader.take(2)?;
    let size = usize::from(u16::from_le_bytes([size[0], size[1]]));
    if size != payload.len() - reader.pos {
        return Err("回放数据包长度不符".into());
    }
    Ok(reader)
}

/// 位置更新包：每个实体的编号和可能缺省的 x、y、z（Unity 坐标）。
fn transforms(payload: &[u8]) -> Wire<Vec<(i64, [Option<f32>; 3])>> {
    let mut packet = sized_packet(payload, 1)?;
    packet.varint()?; // 帧号
    packet.varint()?; // 服务器时钟
    let count = packet.varint()?;
    let mut out = Vec::new();
    for _ in 0..count {
        let net = packet.signed()?;
        let mut mask = packet.byte()?;
        if mask == 0 {
            match packet.byte()? {
                0 => {}
                1 | 2 => {
                    mask = 255;
                    packet.signed()?; // 父实体
                }
                _ => return Err("回放里有未知的位置更新".into()),
            }
        }
        // xyz、四元数 xyzw、缩放 xyz；第 7 位以后共用最后一位掩码。只用前三个
        let mut values = [None; 10];
        for (component, value) in values.iter_mut().enumerate() {
            if mask & (1 << component.min(7)) != 0 {
                *value = Some(packet.f32()?);
            }
        }
        out.push((net, [values[0], values[1], values[2]]));
    }
    Ok(out)
}

/// 嵌套消息里的浮点字段 1、2、3（Unity x、y、z）。
fn vector(raw: Option<&[u8]>) -> Wire<Option<[f64; 3]>> {
    match raw {
        Some(raw) if !raw.is_empty() => {
            let parts = Fields::parse(raw)?;
            Ok(Some([parts.f32(1), parts.f32(2), parts.f32(3)]))
        }
        _ => Ok(None),
    }
}

// ---------------------------------------------------------------- 压缩包里的 JSON

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    replay_model_path: String,
    metadata_path: String,
    players_path: String,
    stream_path: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Model {
    id: MatchId,
    #[serde(default)]
    client_version: String,
    duration: Option<f64>,
    winner_team: Option<i64>,
    details: Details,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Details {
    fight_statistic: FightStatistic,
    #[serde(default)]
    unit_infos: Vec<UnitInfo>,
    #[serde(default)]
    units: HashMap<String, Instance>,
    #[serde(default)]
    unit_deaths: Vec<Death>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FightStatistic {
    start_time: f64,
    #[serde(default)]
    data: HashMap<String, PlayerStatistic>,
    total_objective_zones_count: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct PlayerStatistic {
    #[serde(default)]
    unit_data: HashMap<String, UnitStatistic>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UnitStatistic {
    cost: Option<serde_json::Value>,
    spawn_time: Option<f64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Instance {
    client_id: Option<i64>,
    info_index: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UnitInfo {
    cost: Option<serde_json::Value>,
    unit_id: i64,
    #[serde(default)]
    options: Vec<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Death {
    time: Option<f64>,
    killer_net_id: Option<i64>,
    victim_net_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    map_scene_name: Option<String>,
    #[serde(default)]
    map_name: String,
    match_duration_seconds: Option<f64>,
}

#[derive(Deserialize)]
struct Roster {
    players: Vec<RosterPlayer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RosterPlayer {
    id: i64,
    #[serde(default)]
    name: String,
    team_side: String,
}

fn member(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let entry = zip.by_name(name).map_err(|_| "回放缺少清单指定的文件")?;
    if entry.is_dir() || entry.size() > limit {
        return Err("回放内容大小异常".into());
    }
    let mut bytes = Vec::new();
    entry
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取回放内容失败：{e}"))?;
    if bytes.len() as u64 > limit {
        return Err("回放内容过大".into());
    }
    Ok(bytes)
}

fn json<T: DeserializeOwned>(
    zip: &mut ZipArchive<File>,
    name: &str,
    limit: u64,
) -> Result<T, String> {
    serde_json::from_slice(&member(zip, name, limit)?).map_err(|e| format!("回放内容无法解析：{e}"))
}

// ---------------------------------------------------------------- 整理

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    p: [f64; 3],
}

enum EntityKind {
    Supply(SupplyStock),
    Unit {
        unit: i64,
        info: Option<usize>,
        status: UnitStatusTrack,
        /// 防空雷达开关历史（回放毫秒与 0/1 状态；单位出生默认 0=关闭）。
        radar: Vec<(i64, u8)>,
    },
    Missile {
        ammo: Option<i64>,
        source: Option<i64>,
        target: Option<i64>,
    },
}

#[derive(Default)]
struct SupplyStock {
    awaiting_landing: bool,
    points: Option<f64>,
    weight_kg: Vec<(i64, i64)>,
    active: Vec<(i64, i64)>,
}

impl SupplyStock {
    fn record(&mut self, ms: i64, points: f64) {
        if !points.is_finite() {
            return;
        }
        if self.points.is_some_and(|last| points < last) {
            // 游戏每次消耗都会触发一秒光效，期间再次消耗就续接。
            let until = ms.saturating_add(1000);
            match self.active.last_mut() {
                Some(last) if ms <= last.1 => last.1 = until,
                _ => self.active.push((ms, until)),
            }
        }
        self.points = Some(points);
        let kg = points.round().max(0.0) as i64;
        if self.weight_kg.last().is_none_or(|s| s.1 != kg) {
            self.weight_kg.push((ms, kg));
        }
    }
}

struct Entity {
    id: i64,
    player: i64,
    born: i64,
    end: Option<i64>,
    /// 回放毫秒与 Unity 坐标。
    track: Vec<(i64, [f64; 3])>,
    kind: EntityKind,
}

struct Shot {
    ms: i64,
    shooter: i64,
    ammo: i64,
    target: Option<i64>,
    point: Option<[f64; 3]>,
}

struct Capture {
    ms: i64,
    zone: i64,
    side: Option<i64>,
    player: i64,
    taken: bool,
}

fn round_to(value: f64, scale: f64) -> f64 {
    (value * scale).round() / scale
}

fn r2(value: f64) -> f64 {
    round_to(value, 100.0)
}

fn r1(value: f64) -> f64 {
    round_to(value, 10.0)
}

/// 读取回放压缩包并整理成场景。`id` 用来核对文件属于这场比赛。
pub fn build(path: &Path, id: MatchId) -> Result<ReplaySceneFile, String> {
    open(path, Some(id))
}

/// 不核对比赛编号，供命令行工具读取任意回放。
pub fn read(path: &Path) -> Result<ReplaySceneFile, String> {
    open(path, None)
}

fn open(path: &Path, id: Option<MatchId>) -> Result<ReplaySceneFile, String> {
    let file = File::open(path).map_err(|e| format!("打开回放失败：{e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_ARCHIVE_BYTES {
        return Err("回放文件超过 256 MiB".into());
    }
    let mut zip = ZipArchive::new(file).map_err(|_| "无法打开回放 ZIP，文件可能不完整")?;
    let manifest: Manifest = json(&mut zip, "manifest.json", 256 * 1024)?;
    if manifest.format_version != 1 {
        return Err(format!("暂不支持回放格式 {}", manifest.format_version));
    }
    let model: Model = json(&mut zip, &manifest.replay_model_path, 64 * 1024 * 1024)?;
    if let Some(id) = id.filter(|&id| id != model.id) {
        return Err(format!("文件属于对局 {}，当前对局为 {id}", model.id));
    }
    let metadata: Metadata = json(&mut zip, &manifest.metadata_path, 1024 * 1024)?;
    let roster: Roster = json(&mut zip, &manifest.players_path, 1024 * 1024)?;
    let stream = member(&mut zip, &manifest.stream_path, MAX_ARCHIVE_BYTES)?;
    assemble(model, metadata, roster, &stream)
}

/// 解析 0xd1 0x00（NetworkUnitValuesSync）同步包中的防空雷达开关命令：
/// - 包体为 entityCount × (netId: signed, propCount: varint, propCount × (propId: u8 [+ 2B when 0xff], blob: varint-len))
/// - propId === 0x0a（UnitCommand）内字段 1 === 22（0x16，RadarSwitchCommand），字段 2 首字节 bit 0 表示雷达开启（1）/ 关闭（0）
///   （0x01 移动防空开 / 0x03 固定部署 SAM 开 / 0x00 或 0x02 关；单位出生默认关闭）。
fn read_unit_sync_frame(
    payload: &[u8],
    ms: i64,
    index: &HashMap<i64, usize>,
    entities: &mut [Entity],
) -> Wire<()> {
    let mut packet = sized_packet(payload, 2)?;
    let entity_count = packet.varint()?;
    for _ in 0..entity_count {
        let net = packet.signed()?;
        let prop_count = packet.varint()?;
        let mut entity_idx: Option<Option<usize>> = None;
        for _ in 0..prop_count {
            let prop_id = packet.byte()?;
            if prop_id == 0xff {
                packet.take(2)?; // 扩展同步属性头（实测为 0x00 0xff）
            }
            let blob = packet.blob()?;
            if prop_id != 0x0a || blob.len() < 2 {
                continue;
            }
            let Some(idx) = *entity_idx.get_or_insert_with(|| index.get(&net).copied()) else {
                continue;
            };
            let EntityKind::Unit { radar, .. } = &mut entities[idx].kind else {
                continue;
            };
            let Ok(cmd) = Fields::parse(blob) else {
                continue;
            };
            if cmd.int(1) != Some(22) {
                continue;
            }
            let Some(&first) = cmd.bytes(2).and_then(|d| d.first()) else {
                continue;
            };
            let active = u8::from((first & 1) != 0);
            match radar.last_mut() {
                Some(last) if last.0 == ms => last.1 = active,
                Some(last) if last.1 == active => {}
                _ => radar.push((ms, active)),
            }
        }
    }
    Ok(())
}

fn assemble(
    model: Model,
    metadata: Metadata,
    roster: Roster,
    stream: &[u8],
) -> Result<ReplaySceneFile, String> {
    let (units_table, ammo_table) = &*TABLES;
    let details = &model.details;
    let stats = &details.fight_statistic;
    let start = stats.start_time;

    let mut entities: Vec<Entity> = Vec::new();
    let mut index: HashMap<i64, usize> = HashMap::new();
    let mut offsets: Vec<f64> = Vec::new();
    let mut shots: Vec<Shot> = Vec::new();
    let mut destroyed_buildings = Vec::new();
    let mut supply_blasts = Vec::new();
    let mut captures: Vec<Capture> = Vec::new();
    let mut has_radar_telemetry = false;

    for (field, value) in Reader::new(stream).fields()?.0 {
        let (1, Value::Bytes(message)) = (field, value) else {
            continue;
        };
        let envelope = Fields::parse(message)?;
        let ms = envelope.int(2).unwrap_or(0);
        let payload = envelope.need_bytes(3)?;
        if payload.len() < 2 {
            continue;
        }
        match (payload[0], payload[1]) {
            (0xd2, 0x00) => {
                let mut packet = sized_packet(payload, 2)?;
                let flags = packet.varint()?;
                let key = packet.blob()?;
                if !matches!(key, b"Unit" | b"Missile" | b"Supply") {
                    continue;
                }
                if flags & 2 != 0 {
                    packet.varint()?; // 预制体编号
                }
                let net = packet.signed()?;
                let player = packet.signed()?;
                let descriptor = Fields::parse(packet.blob()?)?;
                let xyz = [packet.f32()?, packet.f32()?, packet.f32()?].map(f64::from);
                let kind = if key == b"Unit" {
                    let instance = details
                        .units
                        .get(&net.to_string())
                        .ok_or("回放里的单位不在对局模型中")?;
                    let info = instance.info_index.and_then(|i| details.unit_infos.get(i));
                    let info = info.ok_or("回放里的单位缺少型号")?;
                    let unit = info.unit_id;
                    if Some(unit) != descriptor.int(1) || Some(player) != instance.client_id {
                        return Err(format!("回放里的单位 {net} 与对局模型不符"));
                    }
                    let spawn = stats
                        .data
                        .get(&player.to_string())
                        .and_then(|p| p.unit_data.get(&net.to_string()))
                        .and_then(|u| u.spawn_time)
                        .filter(|&s| s != 0.0);
                    if let Some(spawn) = spawn {
                        offsets.push(ms as f64 - (spawn - start) * 1000.0);
                    }
                    EntityKind::Unit {
                        unit,
                        info: instance.info_index,
                        status: UnitStatusTrack::initial(&descriptor, unit, &info.options, ms)?,
                        radar: Vec::new(),
                    }
                } else if key == b"Supply" {
                    let mut stock = SupplyStock {
                        awaiting_landing: descriptor.int(7).unwrap_or(0) != 0,
                        ..Default::default()
                    };
                    if descriptor.bytes(1).is_some_and(|v| v.len() == 4) {
                        stock.record(ms, descriptor.f32(1));
                    }
                    EntityKind::Supply(stock)
                } else {
                    let shot =
                        Fields::parse(Fields::parse(descriptor.need_bytes(3)?)?.need_bytes(1)?)?;
                    EntityKind::Missile {
                        ammo: shot.int(3),
                        source: descriptor.int(4),
                        target: shot.int(6),
                    }
                };
                let entity = Entity {
                    id: net,
                    player,
                    born: ms,
                    end: None,
                    track: vec![(ms, xyz)],
                    kind,
                };
                // 同一编号再次出生时替换原记录，但保持原来的先后顺序
                match index.get(&net) {
                    Some(&i) => entities[i] = entity,
                    None => {
                        index.insert(net, entities.len());
                        entities.push(entity);
                    }
                }
            }
            (0xd1, 0x00) => {
                has_radar_telemetry = true;
                // 兼容未知未来版本的扩展同步属性，不中断回放导入
                let _ = read_unit_sync_frame(payload, ms, &index, &mut entities);
            }
            (0xdd, 0x00) => status::read_values(payload, ms, &index, &mut entities)?,
            (0x02, 0x05) => {
                let mut packet = sized_packet(payload, 2)?;
                let Some(&i) = index.get(&packet.signed()?) else {
                    continue;
                };
                let entity = &mut entities[i];
                let EntityKind::Supply(stock) = &mut entity.kind else {
                    continue;
                };
                if stock.awaiting_landing {
                    packet.varint()?; // 组件地址
                    if packet.varint()? == 33 && packet.data.len() - packet.pos == 32 {
                        let xyz = [packet.f32()?, packet.f32()?, packet.f32()?].map(f64::from);
                        entity.born = ms;
                        entity.track.clear();
                        entity.track.push((ms, xyz));
                        stock.awaiting_landing = false;
                    }
                }
            }
            (0x02, 0x18) => status::read_components(payload, ms, &index, &mut entities)?,
            (214, _) => {
                for (net, change) in transforms(payload)? {
                    let Some(&i) = index.get(&net) else { continue };
                    if change.iter().all(Option::is_none) {
                        continue;
                    }
                    let track = &mut entities[i].track;
                    let last = track.last().map(|s| s.1).unwrap_or_default();
                    let xyz = [0, 1, 2].map(|k| change[k].map_or(last[k], f64::from));
                    match track.last_mut() {
                        Some(sample) if sample.0 == ms => sample.1 = xyz,
                        _ => track.push((ms, xyz)),
                    }
                }
            }
            (0xd4, 0x00) => {
                let removal = sized_packet(payload, 2)?.fields()?;
                let net = removal.need_int(1)?;
                if let Some(&i) = index.get(&net) {
                    let entity = &mut entities[i];
                    // SupplyDestroyReason 是五字节移除负载的首字节。0x14 表示爆炸。
                    if let EntityKind::Supply(stock) = &entity.kind
                        && entity.end.is_none()
                        && matches!(removal.bytes(2), Some([0x14, _, _, _, _]))
                    {
                        let sample = if stock.awaiting_landing {
                            entity.track.last()
                        } else {
                            entity.track.first()
                        };
                        if let Some(&(_, position)) = sample {
                            supply_blasts.push((ms, position, stock.awaiting_landing));
                        }
                    }
                    entity.end = Some(ms);
                }
            }
            (0x02, 0x64) => {
                let mut packet = sized_packet(payload, 2)?;
                let shooter = packet.signed()?;
                packet.varint()?; // 组件地址
                let size = packet.varint()?;
                let body = packet.take(
                    usize::try_from(size.saturating_sub(1)).map_err(|_| "回放记录长度异常")?,
                )?;
                let envelope = Fields::parse(body)?;
                if envelope.int(1) == Some(101) {
                    // WeaponShot
                    let shot =
                        Fields::parse(Fields::parse(envelope.need_bytes(3)?)?.need_bytes(1)?)?;
                    shots.push(Shot {
                        ms,
                        shooter,
                        ammo: shot.need_int(3)?,
                        target: shot.int(6),
                        point: vector(shot.bytes(5))?,
                    });
                }
            }
            (0x00, 0x54) => {
                let id = sized_packet(payload, 2)?.fields()?.int(1).unwrap_or(0) as i32;
                destroyed_buildings.push((ms, id));
            }
            (0x00, 0x51) => {
                let message = sized_packet(payload, 2)?.fields()?;
                if message.int(1) == Some(3) {
                    // 目标区归属
                    let update = Fields::parse(message.need_bytes(2)?)?;
                    let zone = Fields::parse(update.need_bytes(1)?)?;
                    captures.push(Capture {
                        ms,
                        zone: zone.need_int(1)?,
                        side: zone.int(2),
                        player: update.need_int(3)?,
                        taken: update.int(2).is_some_and(|v| v != 0),
                    });
                }
            }
            _ => {}
        }
    }

    // 回放流的毫秒与开战时间的差：出生记录给出的差值取中间，留出一秒的出生延迟
    let (Some(low), Some(high)) = (
        offsets.iter().copied().reduce(f64::min),
        offsets.iter().copied().reduce(f64::max),
    ) else {
        return Err("回放里没有可以对齐时钟的出生记录".into());
    };
    let offset = (high - 1000.0 + low) / 2.0;
    let seconds = |ms: i64| (ms as f64 - offset) / 1000.0;
    supply_blasts.sort_by_key(|&(ms, _, _)| ms);
    let supply_explosions = supply_blasts
        .into_iter()
        .map(|(ms, [x, y, z], airborne)| SupplyExplosion {
            t: round_to(seconds(ms), 1000.0),
            x: r1(x),
            z: r1(-z),
            air_y: airborne.then(|| r1(y)),
        })
        .collect();

    // 同一栋楼只取首次摧毁，时间相同时保留数据流中的顺序。
    destroyed_buildings.sort_by_key(|&(ms, _)| ms);
    let mut seen = BTreeSet::new();
    let building_destructions = destroyed_buildings
        .into_iter()
        .filter(|&(_, id)| seen.insert(id))
        .map(|(ms, id)| (r2(seconds(ms)), id))
        .collect();

    let mut deaths: Vec<(f64, i64, i64)> = details
        .unit_deaths
        .iter()
        .filter_map(|d| {
            Some((
                d.time? - start,
                d.killer_net_id.unwrap_or(0),
                d.victim_net_id?,
            ))
        })
        .collect();
    deaths.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let death_of: HashMap<i64, f64> = deaths.iter().map(|&(t, _, victim)| (victim, t)).collect();

    struct Draft {
        unit: SceneUnit,
        samples: Vec<Sample>,
        slots: i64,
    }
    let mut drafts: Vec<Draft> = Vec::new();
    let mut supplies = Vec::new();
    let mut missiles: Vec<(SceneMissile, Vec<Sample>)> = Vec::new();
    for e in entities {
        let samples: Vec<Sample> = e
            .track
            .iter()
            .map(|&(ms, [x, y, z])| Sample {
                t: seconds(ms),
                p: [x, y, -z],
            })
            .collect();
        let born = r2(seconds(e.born));
        let end = e.end.map(|ms| r2(seconds(ms)));
        match e.kind {
            EntityKind::Supply(stock) => {
                if stock.awaiting_landing {
                    continue;
                }
                let [x, _, z] = e.track[0].1;
                let aligned = |ms| round_to(seconds(ms), 1000.0);
                supplies.push(SceneSupply {
                    id: e.id,
                    x: r1(x),
                    z: r1(-z),
                    born: aligned(e.born),
                    end: e.end.map(aligned),
                    weight_kg: stock
                        .weight_kg
                        .into_iter()
                        .map(|(t, kg)| (aligned(t), kg))
                        .collect(),
                    active: stock
                        .active
                        .into_iter()
                        .map(|(a, b)| (aligned(a), aligned(b)))
                        .collect(),
                });
            }
            EntityKind::Unit {
                unit,
                info,
                status,
                radar,
            } => {
                let row = units_table.get(&unit);
                let info = info.and_then(|i| details.unit_infos.get(i));
                let options = info.map_or(&[][..], |i| &i.options[..]);
                let record = stats
                    .data
                    .get(&e.player.to_string())
                    .and_then(|p| p.unit_data.get(&e.id.to_string()));
                let cost = bax_core::loadout::recorded_cost(record.and_then(|u| u.cost.as_ref()))
                    .or_else(|| {
                        bax_core::loadout::recorded_cost(info.and_then(|u| u.cost.as_ref()))
                    });
                let appearance = crate::variants::resolve(unit, options);
                // 游戏的名称表里有的名字带尾随空格
                let name = appearance
                    .as_ref()
                    .map(|v| v.name.clone())
                    .or_else(|| row.map(|r| r.name.clone()))
                    .map(|n| n.trim().to_owned())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("型号 #{unit}"));
                drafts.push(Draft {
                    unit: SceneUnit {
                        id: e.id,
                        player: e.player,
                        unit,
                        kind: UnitClass::of(row.map(|r| r.category), row.map(|r| r.role)),
                        name,
                        cost,
                        thumbnail: appearance.and_then(|v| v.thumbnail),
                        foot: row.is_some_and(|r| r.unit_type == 2),
                        unit_type: row.map(|r| r.unit_type),
                        role: row.map(|r| r.role),
                        status: status.aligned(seconds),
                        options: (!options.is_empty()).then(|| options.to_vec()),
                        radar: (!radar.is_empty()).then(|| {
                            radar
                                .into_iter()
                                .flat_map(|(ms, active)| [r2(seconds(ms)), f64::from(active)])
                                .collect()
                        }),
                        born,
                        end,
                        death: death_of.get(&e.id).copied(),
                        track: Vec::new(),
                        carried: Vec::new(),
                    },
                    samples,
                    slots: row.map_or(0, |r| r.slots),
                });
            }
            EntityKind::Missile {
                ammo,
                source,
                target,
            } => missiles.push((
                SceneMissile {
                    id: e.id,
                    player: e.player,
                    ammo: ammo.unwrap_or(0),
                    source,
                    target,
                    born,
                    end,
                    track: Vec::new(),
                },
                samples,
            )),
        }
    }

    // 搭载：每名玩家能载步兵的非徒步单位
    let mut carriers: HashMap<i64, Vec<Carrier>> = HashMap::new();
    for d in &drafts {
        if d.slots > 0 && !d.unit.foot {
            carriers.entry(d.unit.player).or_default().push(Carrier {
                id: d.unit.id,
                born: d.unit.born,
                death: d.unit.death,
                gone: d.unit.death.or(d.unit.end),
                track: d.samples.clone(),
            });
        }
    }
    let carried: Vec<Vec<(f64, f64, i64)>> = drafts
        .iter()
        .map(|d| match (d.unit.foot, carriers.get(&d.unit.player)) {
            (true, Some(list)) => carried_intervals(&d.samples, d.unit.death, list),
            _ => Vec::new(),
        })
        .collect();

    let used: BTreeSet<i64> = shots
        .iter()
        .map(|s| s.ammo)
        .chain(missiles.iter().map(|m| m.0.ammo))
        .collect();
    let ammo: BTreeMap<String, SceneAmmo> = used
        .into_iter()
        .filter_map(|aid| {
            let row = ammo_table.get(&aid)?;
            Some((
                aid.to_string(),
                SceneAmmo {
                    name: row.name.clone(),
                    kind: row.kind,
                    trajectory: row.trajectory,
                    speed: row.speed,
                    aoe: row.aoe,
                },
            ))
        })
        .collect();

    let unit_ids: BTreeSet<i64> = drafts.iter().map(|d| d.unit.id).collect();
    let shot_rows = shots
        .iter()
        .filter(|s| unit_ids.contains(&s.shooter) && ammo.contains_key(&s.ammo.to_string()))
        .map(|s| {
            let target = s.target.filter(|t| unit_ids.contains(t)).unwrap_or(0);
            let mut row = vec![
                r2(seconds(s.ms)),
                s.shooter as f64,
                s.ammo as f64,
                target as f64,
            ];
            if let Some([x, y, z]) = s.point {
                row.extend([r1(x), r1(y), r1(-z)]);
            }
            row
        })
        .collect();

    let mut control: Vec<SceneControl> = Vec::new();
    let mut latest: HashMap<i64, usize> = HashMap::new();
    for c in &captures {
        let owner = if c.taken { side_of_zone(c.side) } else { None };
        if let Some(&i) = latest.get(&c.zone) {
            if control[i].owner == owner {
                if !control[i].players.contains(&c.player) {
                    control[i].players.push(c.player);
                }
                continue;
            }
        }
        latest.insert(c.zone, control.len());
        control.push(SceneControl {
            t: r2(seconds(c.ms)),
            zone: c.zone,
            owner,
            players: vec![c.player],
        });
    }

    let units = drafts
        .into_iter()
        .zip(carried)
        .map(|(d, carried)| SceneUnit {
            track: flatten(&compact(&d.samples)),
            carried,
            ..d.unit
        })
        .collect();
    let missiles = missiles
        .into_iter()
        .map(|(m, samples)| SceneMissile {
            track: flatten(&compact(&samples)),
            ..m
        })
        .collect();

    let players = roster
        .players
        .iter()
        .filter_map(|p| {
            let team = match p.team_side.to_ascii_lowercase().as_str() {
                "alpha" => SceneSide::Alpha,
                "bravo" => SceneSide::Bravo,
                _ => return None,
            };
            Some(ScenePlayer {
                id: p.id,
                name: p.name.clone(),
                team,
            })
        })
        .collect();

    Ok(ReplaySceneFile {
        format: 1,
        match_id: model.id,
        client: model.client_version.clone(),
        map: metadata.map_scene_name,
        map_name: metadata.map_name,
        duration: r1(metadata
            .match_duration_seconds
            .or(model.duration)
            .unwrap_or(0.0)),
        winner: match model.winner_team {
            Some(0) => Some(SceneSide::Alpha),
            Some(1) => Some(SceneSide::Bravo),
            _ => None,
        },
        players,
        units,
        missiles,
        shots: shot_rows,
        ammo,
        deaths: deaths.into_iter().map(|(t, k, v)| (r2(t), k, v)).collect(),
        control,
        zone_count: stats.total_objective_zones_count,
        building_destructions,
        supplies,
        supply_explosions,
        has_radar_telemetry: has_radar_telemetry.then_some(true),
    })
}

/// 目标区归属记录里的阵营编号：1 为 Alpha，4 为 Bravo（地图的 teamUids）。
fn side_of_zone(side: Option<i64>) -> Option<SceneSide> {
    match side {
        Some(1) => Some(SceneSide::Alpha),
        Some(4) => Some(SceneSide::Bravo),
        _ => None,
    }
}

/// 去掉静止段中间的心跳采样，只留每段的两端。瞬移原样保留，由前端按速度区分（src/replay/tracks.ts）。
fn compact(track: &[Sample]) -> Vec<Sample> {
    let mut out: Vec<Sample> = Vec::with_capacity(track.len());
    for (i, s) in track.iter().enumerate() {
        if let (Some(prev), Some(next)) = (out.last(), track.get(i + 1)) {
            if s.p == prev.p && s.p == next.p {
                continue;
            }
        }
        out.push(*s);
    }
    out
}

fn flatten(track: &[Sample]) -> Vec<f64> {
    track
        .iter()
        .flat_map(|s| [r2(s.t), r1(s.p[0]), r1(s.p[1]), r1(s.p[2])])
        .collect()
}

// ---------------------------------------------------------------- 搭载

struct Carrier {
    id: i64,
    born: f64,
    death: Option<f64>,
    gone: Option<f64>,
    track: Vec<Sample>,
}

impl Carrier {
    fn alive(&self, t0: f64, t1: f64) -> bool {
        self.born <= t1 && self.gone.is_none_or(|g| g >= t0)
    }

    /// t 时刻的位置（相邻采样线性插值，两端保持）。
    fn at(&self, t: f64) -> [f64; 3] {
        let track = &self.track;
        let i = track.partition_point(|s| s.t <= t);
        if i == 0 {
            return track[0].p;
        }
        if i >= track.len() {
            return track[track.len() - 1].p;
        }
        let (a, b) = (track[i - 1], track[i]);
        let k = (t - a.t) / (b.t - a.t).max(1e-6);
        [0, 1, 2].map(|j| a.p[j] + (b.p[j] - a.p[j]) * k)
    }

    /// 载具第一次开到上车点附近、之后又开走的时刻；没有开走时为空。
    fn pickup(&self, here: [f64; 3], t0: f64, t1: f64) -> Option<f64> {
        let mut near = None;
        let mut t = t0;
        while t <= t1 {
            let d = flat_distance(self.at(t), here);
            match near {
                None if d < 25.0 => near = Some(t),
                Some(found) if d > 80.0 => return Some(found),
                _ => {}
            }
            t += 1.0;
        }
        None
    }
}

fn flat_distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    (a[0] - b[0]).hypot(a[2] - b[2])
}

fn distance(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// 徒步单位在载具里时不再报告位置：停在上车处，下车时出现在载具旁。
/// 一段静止以跳到同一玩家某个载具旁结束，或者和接走它的载具一起被击毁，就算在车上。
fn carried_intervals(
    samples: &[Sample],
    death: Option<f64>,
    carriers: &[Carrier],
) -> Vec<(f64, f64, i64)> {
    let mut runs = Vec::new();
    let mut start = 0;
    for i in 1..=samples.len() {
        if i == samples.len() || distance(samples[i].p, samples[start].p) > 0.5 {
            runs.push((start, i - 1));
            start = i;
        }
    }
    let mut intervals: Vec<(f64, f64, i64)> = Vec::new();
    for (first, last) in runs {
        let t0 = samples[first].t;
        let here = samples[first].p;
        match samples.get(last + 1) {
            Some(next) if distance(samples[last].p, next.p) > 40.0 => {
                let (t1, dest) = (next.t, next.p);
                let best = carriers
                    .iter()
                    .filter(|c| c.alive(t1 - 5.0, t1))
                    .map(|c| (flat_distance(c.at(t1), dest), c))
                    .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
                let Some((gap, carrier)) = best else { continue };
                if gap > 40.0 {
                    continue;
                }
                let near = carrier.pickup(here, t0, t1);
                intervals.push((r2(near.unwrap_or(t0)), r2(t1), carrier.id));
            }
            None => {
                let Some(t1) = death else { continue };
                for c in carriers {
                    if c.death.is_some_and(|d| (d - t1).abs() <= 3.0) && c.alive(t0, t1) {
                        if let Some(near) = c.pickup(here, t0, t1) {
                            intervals.push((r2(near), r2(t1), c.id));
                            break;
                        }
                    }
                }
            }
            Some(_) => {}
        }
    }
    let mut merged: Vec<(f64, f64, i64)> = Vec::new();
    for iv in intervals {
        match merged.last_mut() {
            Some(last) if last.2 == iv.2 && iv.0 - last.1 < 1.0 => last.1 = iv.1,
            _ => merged.push(iv),
        }
    }
    merged
}

#[cfg(test)]
mod tests;
