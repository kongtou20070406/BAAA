//! 比赛记录的回放文件。按需读取战报模型或单位离场事件。
mod lifetimes;
use bax_batrace::client::replay::MAX_ARCHIVE_BYTES;
use bax_core::MatchId;
pub(crate) use lifetimes::UnitLifetimes;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_with::{DisplayFromStr, PickFirst, serde_as};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use tempfile::NamedTempFile;
use zip::ZipArchive;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchReplay {
    pub match_id: MatchId,
    pub path: PathBuf,
    pub death_count: usize,
    pub players: Vec<ReplayPlayer>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchDestructions {
    pub updated_unit_values: bool,
    pub match_id: MatchId,
    pub death_count: usize,
    pub players: Vec<ReplayPlayer>,
}

#[derive(Debug, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReplayPlayer {
    pub id: Option<i64>,
    pub name: Option<String>,
    pub units: Vec<ReplayUnit>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReplayUnit {
    pub net_id: Option<i64>,
    pub name: String,
    pub kills: Vec<ReplayKill>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReplayKill {
    pub seconds: Option<i64>,
    pub victim_net_id: Option<i64>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    format_version: u32,
    replay_model_path: String,
    stream_path: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Model {
    #[serde(alias = "id")]
    id: MatchId,
    #[serde(alias = "summary")]
    summary: Option<Summary>,
    #[serde(alias = "details")]
    details: Details,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Summary {
    participants: Vec<Participant>,
}

#[serde_as]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Participant {
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    id: i64,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Details {
    fight_statistic: FightStatistic,
    unit_infos: Vec<UnitInfo>,
    units: BTreeMap<i64, Instance>,
    unit_deaths: Vec<Death>,
}

#[serde_as]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct FightStatistic {
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    start_time: Option<i64>,
    #[serde(default)]
    #[serde_as(as = "serde_with::DefaultOnError<BTreeMap<DisplayFromStr, _>>")]
    data: BTreeMap<i64, ScoreTotals>,
}

#[serde_as]
#[derive(Deserialize, Default)]
#[serde(default, rename_all = "PascalCase")]
struct ScoreTotals {
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    team_id: i64,
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    destruction: i64,
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    destruction_score: i64,
}

#[serde_as]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Instance {
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    net_id: Option<i64>,
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    client_id: Option<i64>,
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    info_index: Option<usize>,
}

#[serde_as]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct UnitInfo {
    #[serde(default, deserialize_with = "bax_batrace::model::optional_unit_cost")]
    cost: Option<i64>,
    #[serde_as(as = "PickFirst<(_, DisplayFromStr)>")]
    unit_id: i64,
    #[serde(default)]
    #[serde_as(as = "Vec<PickFirst<(_, DisplayFromStr)>>")]
    options: Vec<i64>,
}

#[serde_as]
#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Death {
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    time: Option<i64>,
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    killer_net_id: Option<i64>,
    #[serde(default)]
    #[serde_as(as = "Option<PickFirst<(_, DisplayFromStr)>>")]
    victim_net_id: Option<i64>,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct UnitValue {
    pub unit_id: i64,
    pub cost: Option<i64>,
    pub death_time: Option<i64>,
    pub destruction_score: Option<i64>,
}

type UnitValues = BTreeMap<i64, UnitValue>;

#[derive(Default)]
pub(crate) struct ReplayAnalysis {
    pub lifetimes: UnitLifetimes,
    pub units: UnitValues,
}

pub(crate) fn cached_unit_values(
    store: &bax_store::Store,
    id: MatchId,
) -> Result<UnitValues, String> {
    let raw = store
        .reference(&format!("replay-unit-values/{id}"))
        .map_err(|e| e.to_string())?;
    Ok(raw
        .and_then(|v| serde_json::from_str(&v.raw).ok())
        .unwrap_or_default())
}

impl Model {
    /// Credit enemy casualty prices to individual attackers, then reconcile by controller.
    fn verified_scores(&self) -> Option<BTreeMap<i64, i64>> {
        let d = &self.details;
        let players = &d.fight_statistic.data;
        let lookup = |id: i64| {
            let u = d.units.get(&id)?;
            let owner = u.client_id?;
            let team = players.get(&owner)?.team_id;
            (u.net_id.is_none_or(|net| net == id) && matches!(team, 0 | 1))
                .then_some((u, owner, team))
        };
        let mut scores = BTreeMap::<i64, i64>::new();
        let mut totals = BTreeMap::<i64, (i64, i64)>::new();
        let mut victims = BTreeSet::new();
        for death in &d.unit_deaths {
            let (killer, victim) = (death.killer_net_id?, death.victim_net_id?);
            if !victims.insert(victim) {
                return None;
            }
            let (_, owner, attacker_team) = lookup(killer)?;
            let (target, _, victim_team) = lookup(victim)?;
            if attacker_team == victim_team {
                continue;
            }
            let price = d.unit_infos.get(target.info_index?)?.cost?;
            let score = scores.entry(killer).or_default();
            *score = score.checked_add(price)?;
            let total = totals.entry(owner).or_default();
            total.0 += 1;
            total.1 = total.1.checked_add(price)?;
        }
        Some(
            d.units
                .keys()
                .filter_map(|&id| {
                    let (_, owner, _) = lookup(id)?;
                    let p = players.get(&owner)?;
                    (totals.get(&owner).copied().unwrap_or_default()
                        == (p.destruction, p.destruction_score))
                        .then(|| (id, scores.get(&id).copied().unwrap_or(0)))
                })
                .collect(),
        )
    }

    fn unit_values(&self) -> UnitValues {
        let scores = self.verified_scores().unwrap_or_default();
        let mut deaths = BTreeMap::new();
        for event in &self.details.unit_deaths {
            if let (Some(id), Some(time)) = (event.victim_net_id, event.time.filter(|t| *t > 0)) {
                deaths
                    .entry(id)
                    .and_modify(|t: &mut i64| *t = (*t).min(time))
                    .or_insert(time);
            }
        }
        self.details
            .units
            .iter()
            .filter_map(|(&id, unit)| {
                if unit.net_id.is_some_and(|inner| inner != id) {
                    return None;
                }
                let info = self.details.unit_infos.get(unit.info_index?)?;
                Some((
                    id,
                    UnitValue {
                        unit_id: info.unit_id,
                        cost: info.cost,
                        death_time: deaths.get(&id).copied(),
                        destruction_score: scores.get(&id).copied(),
                    },
                ))
            })
            .collect()
    }

    pub(crate) fn archived_destructions(
        self,
        id: MatchId,
        store: &mut bax_store::Store,
        at: bax_core::Timestamp,
    ) -> Result<MatchDestructions, String> {
        let units = self.unit_values();
        let mut list = self.destructions(id)?;
        if !units.is_empty() {
            let key = format!("replay-unit-values/{id}");
            let raw = serde_json::to_string(&units).map_err(|e| e.to_string())?;
            let update = store.reference(&key).and_then(|saved| {
                if saved.is_some_and(|saved| saved.raw == raw) {
                    return Ok(false);
                }
                store.set_reference(&key, &raw, at)?;
                Ok(true)
            });
            match update {
                Ok(updated) => list.updated_unit_values = updated,
                Err(err) => tracing::warn!(%id, %err, "回放单位价格未能缓存"),
            }
        }
        Ok(list)
    }

    pub(crate) fn destructions(self, expected: MatchId) -> Result<MatchDestructions, String> {
        if self.id != expected {
            return Err(format!(
                "摧毁列表属于对局 {}，当前对局为 {expected}",
                self.id
            ));
        }
        let details = self.details;
        let death_count = details.unit_deaths.len();
        let mut kills: BTreeMap<_, Vec<_>> = BTreeMap::new();
        for death in details.unit_deaths {
            let seconds = death
                .time
                .zip(details.fight_statistic.start_time)
                .and_then(|(time, start)| time.checked_sub(start))
                .filter(|&secs| secs >= 0);
            kills
                .entry(death.killer_net_id)
                .or_default()
                .push(ReplayKill {
                    seconds,
                    victim_net_id: death.victim_net_id,
                });
        }
        for events in kills.values_mut() {
            events.sort_by_key(|event| event.seconds.unwrap_or(i64::MAX));
        }
        let mut players = BTreeMap::new();
        for p in self.summary.into_iter().flat_map(|s| s.participants) {
            players.insert(
                Some(p.id),
                ReplayPlayer {
                    id: Some(p.id),
                    name: p.name,
                    units: Vec::new(),
                },
            );
        }
        let names: Vec<_> = details
            .unit_infos
            .iter()
            .map(|info| {
                crate::variants::resolve(info.unit_id, &info.options)
                    .map(|v| v.name)
                    .unwrap_or_else(|| format!("型号 #{}", info.unit_id))
            })
            .collect();
        for (net_id, unit) in details.units {
            if unit.net_id.is_some_and(|inner| inner != net_id) {
                return Err("回放中的单位实例号与索引不一致".into());
            }
            let player = players
                .entry(unit.client_id)
                .or_insert_with(|| ReplayPlayer {
                    id: unit.client_id,
                    name: None,
                    units: Vec::new(),
                });
            player.units.push(ReplayUnit {
                net_id: Some(net_id),
                name: unit
                    .info_index
                    .and_then(|i| names.get(i))
                    .cloned()
                    .unwrap_or_else(|| "未知型号".into()),
                kills: kills.remove(&Some(net_id)).unwrap_or_default(),
            });
        }
        if !kills.is_empty() {
            let unknown = players.entry(None).or_insert_with(|| ReplayPlayer {
                id: None,
                name: None,
                units: Vec::new(),
            });
            unknown
                .units
                .extend(kills.into_iter().map(|(net_id, kills)| ReplayUnit {
                    net_id,
                    name: "未知单位".into(),
                    kills,
                }));
        }
        for player in players.values_mut() {
            player
                .units
                .sort_by_key(|u| (std::cmp::Reverse(u.kills.len()), u.net_id));
        }
        Ok(MatchDestructions {
            updated_unit_values: false,
            match_id: self.id,
            death_count,
            players: players.into_values().collect(),
        })
    }
}

fn read_member<T: DeserializeOwned>(
    zip: &mut ZipArchive<File>,
    name: &str,
    limit: u64,
) -> Result<T, String> {
    let bytes = member_bytes(zip, name, limit)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("回放内容无法解析：{e}"))
}

fn member_bytes(zip: &mut ZipArchive<File>, name: &str, limit: u64) -> Result<Vec<u8>, String> {
    let member = zip.by_name(name).map_err(|_| "回放缺少清单指定的文件")?;
    if member.is_dir() || member.size() > limit {
        return Err("回放条目大小异常".into());
    }
    let mut bytes = Vec::new();
    member
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("读取回放内容失败：{e}"))?;
    if bytes.len() as u64 > limit {
        return Err("回放条目过大".into());
    }
    Ok(bytes)
}

fn open_model(path: &Path, id: MatchId) -> Result<(ZipArchive<File>, Manifest, Model), String> {
    let file = File::open(path).map_err(|e| format!("打开回放失败：{e}"))?;
    if file.metadata().map_err(|e| e.to_string())?.len() > MAX_ARCHIVE_BYTES {
        return Err("回放文件超过 256 MiB".into());
    }
    let mut archive = ZipArchive::new(file).map_err(|_| "无法打开回放 ZIP，文件可能不完整")?;
    let manifest: Manifest = read_member(&mut archive, "manifest.json", 256 * 1024)?;
    if manifest.format_version != 1 {
        return Err(format!("暂不支持回放格式 {}", manifest.format_version));
    }
    let model: Model = read_member(&mut archive, &manifest.replay_model_path, 32 * 1024 * 1024)?;
    if model.id != id {
        return Err(format!("文件属于对局 {}，当前对局为 {id}", model.id));
    }
    Ok((archive, manifest, model))
}

fn decode(path: &Path, id: MatchId) -> Result<MatchReplay, String> {
    let list = open_model(path, id)?.2.destructions(id)?;
    Ok(MatchReplay {
        match_id: list.match_id,
        path: path.to_owned(),
        death_count: list.death_count,
        players: list.players,
    })
}

pub(crate) fn local_analysis(cache: &Path, game: Option<&Path>, id: MatchId) -> ReplayAnalysis {
    let mut units = UnitValues::new();
    let result = local_with(cache, game, id, |path, id| {
        let (mut archive, manifest, model) = open_model(path, id)?;
        units = model.unit_values();
        let stream = manifest.stream_path.ok_or("回放缺少事件流")?;
        let bytes = member_bytes(&mut archive, &stream, MAX_ARCHIVE_BYTES)?;
        lifetimes::decode(&bytes, &model.details).map_err(|e| format!("回放事件流无法解析：{e}"))
    });
    ReplayAnalysis {
        units,
        lifetimes: result.ok().flatten().unwrap_or_default(),
    }
}

pub fn game_dir() -> Option<PathBuf> {
    Some(
        PathBuf::from(std::env::var_os("USERPROFILE")?)
            .join("AppData/LocalLow/SteelBalalaikaStudio/BrokenArrow/Downloads/Replays"),
    )
}

fn filename(id: MatchId) -> String {
    format!("fight_{id}.replay.zip")
}

pub(crate) fn local(
    cache: &Path,
    game: Option<&Path>,
    id: MatchId,
) -> Result<Option<MatchReplay>, String> {
    local_with(cache, game, id, decode)
}

fn local_with<T>(
    cache: &Path,
    game: Option<&Path>,
    id: MatchId,
    mut read: impl FnMut(&Path, MatchId) -> Result<T, String>,
) -> Result<Option<T>, String> {
    let name = filename(id);
    let mut error = None;
    let cached = cache.join(&name);
    if cached.try_exists().map_err(|e| e.to_string())? {
        match read(&cached, id) {
            Ok(view) => return Ok(Some(view)),
            Err(e) => error = Some(e),
        }
    }
    let entries = match game.map(fs::read_dir).transpose() {
        Ok(Some(entries)) => entries,
        Ok(None) => return error.map_or(Ok(None), Err),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return error.map_or(Ok(None), Err),
        Err(e) => return Err(format!("无法查看游戏回放目录：{e}")),
    };
    let suffix = format!("_{name}");
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let file_name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        if file_name != name && !file_name.ends_with(&suffix) {
            continue;
        }
        match read(&entry.path(), id) {
            Ok(view) => return Ok(Some(view)),
            Err(e) => error = Some(e),
        }
    }
    error.map_or(Ok(None), Err)
}

pub(crate) fn stage(cache: &Path) -> Result<NamedTempFile, String> {
    fs::create_dir_all(cache)
        .and_then(|()| NamedTempFile::new_in(cache))
        .map_err(|e| format!("创建回放临时文件失败：{e}"))
}

pub(crate) fn publish(
    staged: NamedTempFile,
    cache: &Path,
    id: MatchId,
) -> Result<MatchReplay, String> {
    let mut view = decode(staged.path(), id)?;
    let path = cache.join(filename(id));
    staged
        .persist(&path)
        .map_err(|e| format!("保存回放失败：{e}"))?;
    view.path = path;
    Ok(view)
}

pub(crate) fn import(cache: &Path, id: MatchId, path: &Path) -> Result<MatchReplay, String> {
    let source = File::open(path).map_err(|e| format!("打开回放失败：{e}"))?;
    let mut staged = stage(cache)?;
    let length = io::copy(
        &mut source.take(MAX_ARCHIVE_BYTES + 1),
        staged.as_file_mut(),
    )
    .map_err(|e| format!("复制回放失败：{e}"))?;
    if length > MAX_ARCHIVE_BYTES {
        return Err("回放文件超过 256 MiB".into());
    }
    publish(staged, cache, id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn instance_scores_keep_zeroes_and_only_credit_verified_enemy_casualties() {
        let mut data = json!({"Id":91,"Details":{"FightStatistic":{"Data":{
            "1":{"Destruction":"1","DestructionScore":"125"},"2":{"TeamId":1},"3":{}}},
            "Units":{"10":{"ClientId":"1","InfoIndex":0},"11":{"ClientId":1,"InfoIndex":0},
                     "20":{"ClientId":2,"InfoIndex":"1"},"30":{"ClientId":3,"InfoIndex":1}},
            "UnitInfos":[{"UnitId":7,"Cost":"0"},{"UnitId":8,"Cost":125}],
            "UnitDeaths":[{"KillerNetId":10,"VictimNetId":20},{"KillerNetId":"10","VictimNetId":30}]}});
        let read = |v| {
            serde_json::from_value::<Model>(v)
                .expect("测试回放模型")
                .unit_values()
        };
        let units = read(data.clone());
        assert_eq!(units[&10].destruction_score, Some(125));
        assert_eq!(units[&11].destruction_score, Some(0));
        data["Details"]["FightStatistic"]["Data"]["1"]["DestructionScore"] = json!(250);
        let units = read(data.clone());
        assert_eq!(units[&10].destruction_score, None);
        assert_eq!(units[&20].destruction_score, Some(0));
        data["Details"]["UnitDeaths"][1]["VictimNetId"] = json!(20);
        assert!(read(data).values().all(|u| u.destruction_score.is_none()));
        let old: UnitValue =
            serde_json::from_value(json!({"unit_id":7,"cost":0,"death_time":null}))
                .expect("旧版单位出兵记录");
        assert_eq!(old.destruction_score, None);
    }

    #[test]
    fn online_metadata_joins_string_ids_and_keeps_unknown_victims() {
        let raw = json!({"id":91, "summary":{"Participants":[{"Id":"12","Name":"007"}]},
            "details":{"FightStatistic":{"StartTime":"900"},"UnitInfos":[{"UnitId":"3","Options":["471"]}],
            "Units":{"7":{"ClientId":"12","InfoIndex":"0","NetId":"7"}},
            "UnitDeaths":[{"KillerNetId":"7","VictimNetId":"99","Time":"912"}]}});
        let parse = || serde_json::from_value::<Model>(raw.clone()).expect("meta");
        assert!(parse().destructions(MatchId(90)).is_err());
        let list = parse().destructions(MatchId(91)).expect("本场摧毁");
        assert_eq!(list.death_count, 1);
        assert_eq!(list.players[0].name.as_deref(), Some("007"));
        let kill = &list.players[0].units[0].kills[0];
        assert_eq!((kill.seconds, kill.victim_net_id), (Some(12), Some(99)));
    }

    #[test]
    fn report_prefers_replay_prices_and_deaths_and_reuses_remote_metadata_offline() {
        use bax_core::Timestamp;
        use bax_store::{ReportMeta, Store};
        let id = MatchId(91);
        let now = Timestamp::from_secs(10);
        let mut store = Store::open_in_memory().expect("测试数据库");
        let report = json!({"matchInfo":{"Type":1,"StartTime":100,"Data":{"1":{"TeamId":0,"UnitData":{
            "7":{"Id":3,"Cost":80,"SpawnTime":100},
            "8":{"Id":3,"Cost":80,"SpawnTime":101,"WasRefunded":true},
            "9":{"Id":3,"Cost":80,"SpawnTime":102},
            "10":{"Id":3,"Cost":80,"SpawnTime":103}
        }}}}});
        store
            .save_report(id, &report.to_string(), ReportMeta::default(), now)
            .expect("保存战报");
        let meta = json!({"Id":91,"Details":{"FightStatistic":{"StartTime":100},
            "Units":{"7":{"InfoIndex":0},"8":{"InfoIndex":1},"9":{"InfoIndex":2},"10":{"InfoIndex":3}},
            "UnitInfos":[{"UnitId":3,"Cost":"125"},{"UnitId":3,"Cost":120},{"UnitId":3,"Cost":0},{"UnitId":4,"Cost":999}],
            "UnitDeaths":[{"Time":110,"VictimNetId":7},{"Time":112,"VictimNetId":8}]}});
        let parse = || serde_json::from_value::<Model>(meta.clone()).expect("回放元数据");
        assert!(
            parse()
                .archived_destructions(MatchId(92), &mut store, now)
                .is_err()
        );
        assert!(
            parse()
                .archived_destructions(id, &mut store, now)
                .expect("首次写入")
                .updated_unit_values
        );
        assert!(
            !parse()
                .archived_destructions(id, &mut store, now)
                .expect("重复读取")
                .updated_unit_values
        );
        let report = |local| {
            crate::postmatch::load_view(&store, id, &local)
                .expect("读取战报")
                .expect("已归档的战报")
                .analysis
                .expect("自定义比赛的统计")
        };
        let cached = report(ReplayAnalysis::default());
        assert_eq!(cached.estimated_unit_count, 0);
        let row = &cached.players[0].composition[0];
        assert_eq!((row.value, row.loss_value), (325, 125));
        let mut local = ReplayAnalysis::default();
        local.units.insert(
            7,
            UnitValue {
                unit_id: 3,
                cost: Some(135),
                death_time: None,
                destruction_score: None,
            },
        );
        let local = report(local);
        let row = &local.players[0].composition[0];
        assert_eq!((row.value, row.loss_value), (335, 135));
    }

    fn fixture(path: &Path, id: MatchId, version: u32) {
        fixture_with_stream(path, id, version, &[]);
    }

    fn fixture_with_stream(path: &Path, id: MatchId, version: u32, stream: &[u8]) {
        let mut zip = ZipWriter::new(File::create(path).expect("文件"));
        let model = json!({
            "Id":id, "Summary":{"Participants":[{"Id":11,"Name":"Ash"},{"Id":12,"Name":"Birch"}]},
            "Details":{"FightStatistic":{"StartTime":1000},"UnitInfos":[{"UnitId":3,"Options":[471]}],
            "Units":{"20":{"NetId":20,"ClientId":11,"InfoIndex":0},"21":{"ClientId":11,"InfoIndex":0},
                     "22":{"ClientId":12,"InfoIndex":9}},"UnitDeaths":[
                {"Time":1030,"KillerNetId":20,"VictimNetId":99},{"Time":1010,"KillerNetId":20,"VictimNetId":22},
                {"KillerNetId":404,"VictimNetId":21}]}
        });
        for (name, json) in [
            (
                "manifest.json",
                json!({"formatVersion":version,"replayModelPath":"nested/model.json","streamPath":"nested/game.bin"}),
            ),
            ("nested/model.json", model),
        ] {
            zip.start_file(name, SimpleFileOptions::default())
                .expect("成员");
            zip.write_all(json.to_string().as_bytes()).expect("内容");
        }
        zip.start_file("nested/game.bin", SimpleFileOptions::default())
            .expect("事件流");
        zip.write_all(stream).expect("事件");
        zip.finish().expect("ZIP");
    }

    #[test]
    fn refund_lifetimes_require_one_matching_creation_and_removal() {
        // 同型号实例 20、21 都在 1000 ms 生成。只有 20 在 2500 ms 离场。
        let spawn = |id: u8| {
            let mut frame = vec![10, 20, 16, 0xe8, 7, 26, 15, 0xd2, 0, 11, 0, 0, 4];
            frame.extend(b"Unit");
            frame.extend([id * 2, 2, 2, 8, 3]);
            frame
        };
        let remove = [10, 11, 16, 0xc4, 0x13, 26, 6, 0xd4, 0, 2, 0, 8, 20];
        let mut stream = [spawn(20), spawn(21)].concat();
        stream.extend(remove);
        let dir = tempfile::tempdir().expect("目录");
        let id = MatchId(42);
        let file = dir.path().join(filename(id));
        fixture_with_stream(&file, id, 1, &stream);
        let times = local_analysis(dir.path(), None, id).lifetimes;
        assert_eq!(times.duration("20", 3), Some(2));
        assert_eq!(times.duration("21", 3), None);
        assert_eq!(times.duration("20", 4), None);
        for invalid in [
            [remove.as_slice(), &stream].concat(),
            [stream.as_slice(), &spawn(20)].concat(),
            [stream.as_slice(), &[10, 10]].concat(),
        ] {
            fixture_with_stream(&file, id, 1, &invalid);
            assert_eq!(
                local_analysis(dir.path(), None, id)
                    .lifetimes
                    .duration("20", 3),
                None
            );
            assert_eq!(decode(&file, id).expect("摧毁明细仍然可读").death_count, 3);
        }
        fixture_with_stream(&file, MatchId(43), 1, &stream);
        assert_eq!(
            local_analysis(dir.path(), None, id)
                .lifetimes
                .duration("20", 3),
            None
        );
    }

    #[test]
    fn discovery_and_reimport_keep_instances_events_and_the_last_valid_file() {
        let tmp = tempfile::tempdir().expect("临时目录");
        let game = tmp.path().join("game");
        let cache = tmp.path().join("cache");
        fs::create_dir(&game).expect("目录");
        let id = MatchId(9000001);
        let original = game.join(format!("ru_{}", filename(id)));
        fixture(&original, id, 1);
        assert!(
            local(&cache, Some(&game), MatchId(1))
                .expect("查找")
                .is_none()
        );
        let found = local(&cache, Some(&game), id)
            .expect("读取")
            .expect("有录像");
        assert_eq!(found.path, original);
        assert_eq!(found.death_count, 3);
        let ash = found
            .players
            .iter()
            .find(|p| p.id == Some(11))
            .expect("玩家");
        assert_eq!(ash.units.len(), 2);
        assert_eq!(ash.units[0].name, "BMP-3M Epokha");
        assert_eq!(ash.units[0].kills[0].seconds, Some(10));
        assert_eq!(ash.units[0].kills[1].victim_net_id, Some(99));
        assert!(ash.units[1].kills.is_empty());
        let unknown = found
            .players
            .iter()
            .find(|p| p.id.is_none())
            .expect("未知归属");
        assert_eq!(unknown.units[0].net_id, Some(404));
        assert_eq!(unknown.units[0].kills[0].seconds, None);
        for _ in 0..2 {
            assert_eq!(import(&cache, id, &original).expect("导入").death_count, 3);
        }
        let saved = fs::read(cache.join(filename(id))).expect("归档");
        for (other, version) in [(MatchId(42), 1), (id, 2)] {
            fixture(&original, other, version);
            assert!(import(&cache, id, &original).is_err());
        }
        fs::write(&original, b"partial").expect("部分下载");
        assert!(import(&cache, id, &original).is_err());
        assert_eq!(fs::read(cache.join(filename(id))).expect("已有归档"), saved);
        assert_eq!(
            local(&cache, None, id)
                .expect("离线")
                .expect("归档")
                .death_count,
            3
        );
        assert_eq!(fs::read_dir(cache).expect("目录").count(), 1);
    }
}
