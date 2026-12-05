//! 用手工编码的虚构回放检查场景整理：时钟对齐、轨迹压缩、导弹、开火、搭载、目标区易手。
use super::*;
use serde_json::json;
use std::io::Write;
use zip::{ZipWriter, write::SimpleFileOptions};

// ---------------------------------------------------------------- 编码

fn varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let b = (v & 127) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 128);
    }
}

fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

fn int(n: u64, v: u64, out: &mut Vec<u8>) {
    varint(n << 3, out);
    varint(v, out);
}

fn bytes(n: u64, b: &[u8], out: &mut Vec<u8>) {
    varint((n << 3) | 2, out);
    varint(b.len() as u64, out);
    out.extend_from_slice(b);
}

fn float(n: u64, f: f32, out: &mut Vec<u8>) {
    varint((n << 3) | 5, out);
    out.extend_from_slice(&f.to_le_bytes());
}

fn sized(header: &[u8], body: &[u8]) -> Vec<u8> {
    let mut out = header.to_vec();
    out.extend_from_slice(&u16::try_from(body.len()).expect("包长").to_le_bytes());
    out.extend_from_slice(body);
    out
}

/// 回放流里的一条记录：字段 1 包着 {2: 毫秒, 3: 数据包}。
fn record(stream: &mut Vec<u8>, ms: u64, payload: &[u8]) {
    let mut envelope = Vec::new();
    int(2, ms, &mut envelope);
    bytes(3, payload, &mut envelope);
    bytes(1, &envelope, stream);
}

fn spawn(key: &[u8], net: i64, player: i64, descriptor: &[u8], xyz: [f32; 3]) -> Vec<u8> {
    let mut body = Vec::new();
    varint(0, &mut body);
    varint(key.len() as u64, &mut body);
    body.extend_from_slice(key);
    varint(zigzag(net), &mut body);
    varint(zigzag(player), &mut body);
    varint(descriptor.len() as u64, &mut body);
    body.extend_from_slice(descriptor);
    for v in xyz {
        body.extend_from_slice(&v.to_le_bytes());
    }
    sized(&[0xd2, 0x00], &body)
}

fn unit(unit_id: u64) -> Vec<u8> {
    let mut d = Vec::new();
    int(1, unit_id, &mut d);
    d
}

/// 弹药与目标包两层：{3: {1: {3: 弹药, 6: 目标, 5: 目标点}}}。
fn shot_message(ammo: u64, target: Option<u64>, point: Option<[f32; 3]>) -> Vec<u8> {
    let mut shot = Vec::new();
    int(3, ammo, &mut shot);
    if let Some(t) = target {
        int(6, t, &mut shot);
    }
    if let Some([x, y, z]) = point {
        let mut v = Vec::new();
        float(1, x, &mut v);
        float(2, y, &mut v);
        float(3, z, &mut v);
        bytes(5, &v, &mut shot);
    }
    let mut inner = Vec::new();
    bytes(1, &shot, &mut inner);
    inner
}

fn missile(ammo: u64, source: u64, target: u64) -> Vec<u8> {
    let mut d = Vec::new();
    bytes(3, &shot_message(ammo, Some(target), None), &mut d);
    int(4, source, &mut d);
    d
}

fn moves(entries: &[(i64, [f32; 3])]) -> Vec<u8> {
    let mut body = Vec::new();
    varint(1, &mut body);
    varint(1, &mut body);
    varint(entries.len() as u64, &mut body);
    for (net, xyz) in entries {
        varint(zigzag(*net), &mut body);
        body.push(0b111);
        for v in xyz {
            body.extend_from_slice(&v.to_le_bytes());
        }
    }
    sized(&[214], &body)
}

fn remove(net: u64) -> Vec<u8> {
    let mut body = Vec::new();
    int(1, net, &mut body);
    sized(&[0xd4, 0x00], &body)
}

fn remove_supply(net: u64, reason: &[u8]) -> Vec<u8> {
    let mut body = Vec::new();
    int(1, net, &mut body);
    bytes(2, reason, &mut body);
    sized(&[0xd4, 0], &body)
}

fn fire(shooter: i64, ammo: u64, target: Option<u64>, point: Option<[f32; 3]>) -> Vec<u8> {
    let mut envelope = Vec::new();
    int(1, 101, &mut envelope);
    bytes(3, &shot_message(ammo, target, point), &mut envelope);
    let mut body = Vec::new();
    varint(zigzag(shooter), &mut body);
    varint(7, &mut body);
    varint(envelope.len() as u64 + 1, &mut body);
    body.extend_from_slice(&envelope);
    sized(&[0x02, 0x64], &body)
}

fn capture(zone: u64, side: u64, player: u64, taken: bool) -> Vec<u8> {
    let mut z = Vec::new();
    int(1, zone, &mut z);
    int(2, side, &mut z);
    let mut update = Vec::new();
    bytes(1, &z, &mut update);
    int(2, u64::from(taken), &mut update);
    int(3, player, &mut update);
    let mut body = Vec::new();
    int(1, 3, &mut body);
    bytes(2, &update, &mut body);
    sized(&[0x00, 0x51], &body)
}

// ---------------------------------------------------------------- 虚构对局

const MATCH: MatchId = MatchId(9000002);
// 开战时刻（Unix 秒）；出生记录比统计里的出生时间晚 2 秒，时钟偏移为 (2000 − 1000 + 2000) / 2 = 1500 毫秒
const START: i64 = 1_000;
const DELAY: u64 = 2_000;

fn ms(seconds: u64) -> u64 {
    seconds * 1000 + DELAY
}

fn stream() -> Vec<u8> {
    let mut s = Vec::new();
    // 11 号玩家：BMP-3（可载 7 人）和一队摩托化步兵；12 号玩家：T-72B
    let mut bmp = unit(3);
    float(6, 18.0, &mut bmp);
    record(
        &mut s,
        ms(10),
        &spawn(b"Unit", 20, 11, &bmp, [100.0, 10.0, 200.0]),
    );
    record(
        &mut s,
        ms(10),
        &spawn(b"Unit", 21, 11, &unit(60), [103.0, 10.0, 200.0]),
    );
    record(
        &mut s,
        ms(12),
        &spawn(b"Unit", 30, 12, &unit(9), [2000.0, 30.0, 200.0]),
    );
    record(&mut s, ms(12), &spawn(b"Decal", 99, 12, &unit(1), [0.0; 3]));
    // 步兵原地不动（心跳），BMP 开出 400 米再停下，步兵在 BMP 旁边出现：下车
    for t in 11..=40u64 {
        let bmp = 100.0 + (t.saturating_sub(15).min(20) as f32) * 20.0;
        let mut entries = vec![(20, [bmp, 10.0, 200.0])];
        entries.push((
            21,
            if t < 40 {
                [103.0, 10.0, 200.0]
            } else {
                [bmp + 3.0, 10.0, 205.0]
            },
        ));
        record(&mut s, ms(t), &moves(&entries));
    }
    // BMP 同时掉血、受压制，装填和机动受损；三秒后修复。
    let mut values = vec![0xa2, 1, 4];
    values.extend(11.5_f32.to_le_bytes());
    values.extend([5, 4]);
    values.extend(850_f32.to_le_bytes());
    let mut frame = vec![1, 4, 1];
    varint(zigzag(20), &mut frame);
    varint(values.len() as u64, &mut frame);
    frame.extend(values);
    record(&mut s, ms(45), &sized(&[0xdd, 0], &frame));
    for (t, json) in [
        (45, r#"{"Mobility":2,"Targeting":0,"Loading":1,"Optics":0}"#),
        (48, ""),
    ] {
        let mut packet = Vec::new();
        varint(zigzag(20), &mut packet);
        varint(0, &mut packet);
        varint(json.len() as u64 + 2, &mut packet);
        varint(json.len() as u64, &mut packet);
        packet.extend(json.bytes());
        record(&mut s, ms(t), &sized(&[2, 24], &packet));
    }
    // T-72B 发射一枚炮射导弹打 BMP，导弹飞两秒后移除；随后炮击一个地点
    record(
        &mut s,
        ms(50),
        &spawn(
            b"Missile",
            40,
            12,
            &missile(5, 30, 20),
            [2000.0, 33.0, 200.0],
        ),
    );
    record(&mut s, ms(51), &moves(&[(40, [1250.0, 25.0, 200.0])]));
    record(&mut s, ms(52), &remove(40));
    record(&mut s, ms(53), &fire(30, 1, Some(20), None));
    record(
        &mut s,
        ms(54),
        &fire(30, 4, None, Some([600.0, 0.0, 250.0])),
    );
    // 未知射手和未知弹药的开火不进场景
    record(&mut s, ms(55), &fire(77, 1, Some(20), None));
    record(&mut s, ms(55), &fire(30, 999_999, Some(20), None));
    let mut building = Vec::new();
    int(1, -620688562i64 as u64, &mut building);
    record(&mut s, ms(50), &sized(&[0, 0x53], &building)); // 受损仍显示原色
    record(&mut s, ms(58), &sized(&[0, 0x54], &building));
    record(&mut s, ms(56), &sized(&[0, 0x54], &building)); // 重复记录取最早时间
    record(&mut s, ms(56), &sized(&[0, 0x54], &[])); // protobuf 默认编号为零
    // 目标区 7：Alpha 占领（两名玩家先后到场），之后被清空
    record(&mut s, ms(60), &capture(7, 1, 11, true));
    record(&mut s, ms(61), &capture(7, 1, 12, true));
    let mut stock = Vec::new();
    float(1, 500.0, &mut stock);
    record(
        &mut s,
        ms(62),
        &spawn(b"Supply", 80, 11, &stock, [106.0, 10.0, 206.0]),
    );
    for (t, points) in [
        (ms(63), 500.0_f32),
        (ms(64), 482.0),
        (ms(64) + 500, 461.0),
        (ms(72), 400.0),
    ] {
        let mut frame = vec![1, 4, 1];
        varint(zigzag(80), &mut frame);
        frame.extend([7, 0xa2, 3, 4]);
        frame.extend(points.to_le_bytes());
        record(&mut s, t, &sized(&[0xdd, 0], &frame));
    }
    record(&mut s, ms(73), &remove_supply(80, &[20, 30, 0, 0, 0]));
    int(7, 1, &mut stock);
    for id in [81, 82] {
        record(
            &mut s,
            ms(75),
            &spawn(b"Supply", id, 12, &stock, [440.0, 200.0, 804.0]),
        );
    }
    let mut landed = Vec::new();
    varint(zigzag(81), &mut landed);
    landed.extend([0, 33]);
    for v in [480.0_f32, 10.0, 811.0] {
        landed.extend(v.to_le_bytes());
    }
    landed.extend([0; 20]);
    record(&mut s, ms(82), &sized(&[2, 5], &landed));
    record(&mut s, ms(82), &remove(82)); // 空中销毁，没有落地圈
    for (id, reason) in [
        (83, &[5, 0, 0, 0, 0][..]),
        (84, &[10, 0, 0, 0, 0]),
        (85, &[0, 0, 0, 0, 0]),
        (86, &[20]),
        (87, &[20, 30, 0, 0, 0]),
    ] {
        record(
            &mut s,
            ms(83),
            &spawn(b"Supply", id, 12, &stock, [410.0, 125.0, 800.0]),
        );
        record(&mut s, ms(85), &remove_supply(id as u64, reason));
    }
    record(&mut s, ms(90), &capture(7, 4, 12, false));
    s
}

fn archive(path: &Path, id: MatchId) {
    let mut zip = ZipWriter::new(File::create(path).expect("文件"));
    let model = json!({
        "Id": id, "ClientVersion": "test-1", "Duration": 120.0, "WinnerTeam": 1,
        "Details": {
            "FightStatistic": {"StartTime": START, "TotalObjectiveZonesCount": 5, "Data": {
                "11": {"UnitData": {"20": {"SpawnTime": START + 10, "Cost": "0"}, "21": {"SpawnTime": START + 10}}},
                "12": {"UnitData": {"30": {"SpawnTime": START + 12}}}}},
            "UnitInfos": [{"UnitId": 3, "Options": [471], "Cost": 90}, {"UnitId": 60, "Cost": 45}, {"UnitId": 9}],
            "Units": {"20": {"ClientId": 11, "InfoIndex": 0}, "21": {"ClientId": 11, "InfoIndex": 1},
                      "30": {"ClientId": 12, "InfoIndex": 2}},
            "UnitDeaths": [{"Time": START + 70, "KillerNetId": 30, "VictimNetId": 20},
                           {"Time": START + 65, "VictimNetId": 21}]
        }
    });
    let members: [(&str, Vec<u8>); 5] = [
        (
            "manifest.json",
            json!({"formatVersion": 1, "replayModelPath": "model.json", "metadataPath": "meta.json",
                   "playersPath": "players.json", "streamPath": "stream.bin"})
            .to_string()
            .into_bytes(),
        ),
        ("model.json", model.to_string().into_bytes()),
        (
            "meta.json",
            json!({"mapSceneName": "Testland", "mapName": "Testland", "matchDurationSeconds": 118.04})
                .to_string()
                .into_bytes(),
        ),
        (
            "players.json",
            json!({"players": [{"id": 11, "name": "Ash", "teamSide": "Alpha"},
                               {"id": 12, "name": "Birch", "teamSide": "Bravo"}]})
            .to_string()
            .into_bytes(),
        ),
        ("stream.bin", stream()),
    ];
    for (name, data) in members {
        zip.start_file(name, SimpleFileOptions::default())
            .expect("成员");
        zip.write_all(&data).expect("内容");
    }
    zip.finish().expect("ZIP");
}

fn scene() -> ReplaySceneFile {
    let tmp = tempfile::tempdir().expect("临时目录");
    let path = tmp.path().join("fight.replay.zip");
    archive(&path, MATCH);
    build(&path, MATCH).expect("场景")
}

#[test]
fn status_tracks_damage_and_repair_on_the_match_clock() {
    let s = scene();
    let bmp = &s.units[0];
    let status = bmp.status.as_ref().expect("BMP 状态");
    assert_eq!(bmp.options.as_deref(), Some(&[471][..]));
    assert_eq!(status.health, [(10.5, 18.0), (45.5, 11.5)]);
    assert_eq!(status.stress, [(10.5, 0.0), (45.5, 850.0)]);
    assert_eq!(
        status.components,
        [(10.5, 0, 0, 0, 0), (45.5, 0, 1, 0, 2), (48.5, 0, 0, 0, 0)]
    );
    assert!(s.units[1].status.is_none());
}

#[test]
fn header_players_and_clock() {
    let s = scene();
    assert_eq!(
        (s.format, s.match_id, s.client.as_str()),
        (1, MATCH, "test-1")
    );
    assert_eq!(
        (s.map.as_deref(), s.map_name.as_str()),
        (Some("Testland"), "Testland")
    );
    assert_eq!(s.duration, 118.0);
    assert_eq!(s.winner, Some(SceneSide::Bravo));
    assert_eq!(s.zone_count, Some(5));
    assert_eq!(s.players.len(), 2);
    assert_eq!(
        (s.players[1].name.as_str(), s.players[1].team),
        ("Birch", SceneSide::Bravo)
    );
    // 出生记录与统计里的出生时间差 2 秒，按 1.5 秒对齐：第 10 秒出生的单位落在 10.5 秒
    let bmp = &s.units[0];
    assert_eq!((bmp.id, bmp.born), (20, 10.5));
    assert_eq!(s.deaths, vec![(65.0, 0, 21), (70.0, 30, 20)]);
}

#[test]
fn units_take_names_classes_and_compacted_tracks() {
    let s = scene();
    assert_eq!(s.units.len(), 3, "未知类型的实体不进场景");
    let bmp = &s.units[0];
    assert_eq!(
        [bmp.cost, s.units[1].cost, s.units[2].cost],
        [Some(0), Some(45), None]
    );
    assert_eq!(bmp.thumbnail.as_deref(), Some("RU_BMP3_EPOKHA-Label.webp"));
    assert_eq!(bmp.name, "BMP-3M Epokha", "按改型选项取名");
    assert_eq!(bmp.kind, UnitClass::Ifv);
    assert_eq!(
        (bmp.unit_type, bmp.foot, bmp.death),
        (Some(4), false, Some(70.0))
    );
    // 前 5 秒原地不动：心跳采样只留首尾（10.5、15.5 秒）；之后每秒 20 米
    let times: Vec<f64> = bmp.track.chunks(4).map(|c| c[0]).collect();
    assert_eq!(&times[..3], &[10.5, 15.5, 16.5]);
    assert_eq!(
        &bmp.track[4..8],
        &[15.5, 100.0, 10.0, -200.0],
        "场景 z 是 −Unity z"
    );
    let squad = &s.units[1];
    assert_eq!(
        (squad.kind, squad.foot, squad.unit_type),
        (UnitClass::Infantry, true, Some(2))
    );
    let tank = &s.units[2];
    assert_eq!((tank.kind, tank.name.as_str()), (UnitClass::Tank, "T-72B"));
    assert_eq!(tank.track, vec![12.5, 2000.0, 30.0, -200.0]);
}

#[test]
fn foot_units_ride_the_carrier_they_get_out_of() {
    let s = scene();
    let squad = &s.units[1];
    // 第 10.5 秒在 BMP 旁边上车，第 40.5 秒在 BMP 停下的地方出现
    assert_eq!(squad.carried, vec![(10.5, 40.5, 20)]);
    assert!(s.units[0].carried.is_empty());
}

#[test]
fn missiles_shots_and_ammo() {
    let s = scene();
    let m = &s.missiles[0];
    assert_eq!(
        (m.id, m.player, m.ammo, m.source, m.target),
        (40, 12, 5, Some(30), Some(20))
    );
    assert_eq!((m.born, m.end), (50.5, Some(52.5)));
    assert_eq!(
        m.track,
        vec![50.5, 2000.0, 33.0, -200.0, 51.5, 1250.0, 25.0, -200.0]
    );
    assert_eq!(
        s.shots,
        vec![
            vec![53.5, 30.0, 1.0, 20.0],
            vec![54.5, 30.0, 4.0, 0.0, 600.0, 0.0, -250.0]
        ]
    );
    let kinds: Vec<_> = s.ammo.iter().map(|(id, a)| (id.as_str(), a.kind)).collect();
    assert_eq!(
        kinds,
        vec![
            ("1", AmmoKind::Shell),
            ("4", AmmoKind::Indirect),
            ("5", AmmoKind::Missile)
        ]
    );
    assert_eq!(s.ammo["5"].name, "TOW-2A");
}

#[test]
fn zone_control_merges_players_until_the_owner_changes() {
    let s = scene();
    assert_eq!(s.control.len(), 2);
    assert_eq!(
        (s.control[0].t, s.control[0].zone, s.control[0].owner),
        (60.5, 7, Some(SceneSide::Alpha))
    );
    assert_eq!(s.control[0].players, vec![11, 12]);
    assert_eq!((s.control[1].t, s.control[1].owner), (90.5, None));
}

#[test]
fn supply_landing_inventory_and_consumption_follow_the_match_clock() {
    let scene = scene();
    assert_eq!(scene.supplies.len(), 2);
    let ground = &scene.supplies[0];
    assert_eq!(
        (ground.id, ground.x, ground.z, ground.born, ground.end),
        (80, 106.0, -206.0, 62.5, Some(73.5))
    );
    assert_eq!(
        ground.weight_kg,
        [(62.5, 500), (64.5, 482), (65.0, 461), (72.5, 400)]
    );
    assert_eq!(ground.active, [(64.5, 66.0), (72.5, 73.5)]);
    let landed = &scene.supplies[1];
    assert_eq!(
        (landed.id, landed.x, landed.z, landed.born),
        (81, 480.0, -811.0, 82.5)
    );
    assert!(landed.active.is_empty());
}

#[test]
fn only_confirmed_supply_explosions_get_replay_effects() {
    let blasts = serde_json::to_value(scene().supply_explosions).expect("补给爆炸记录应能序列化");
    assert_eq!(
        blasts,
        json!([
            {"t": 73.5, "x": 106.0, "z": -206.0},
            {"t": 85.5, "x": 410.0, "z": -800.0, "airY": 125.0}
        ])
    );
}

#[test]
fn serializes_as_the_viewer_scene_file() {
    let value = serde_json::to_value(scene()).expect("JSON");
    assert_eq!(
        value["buildingDestructions"],
        json!([[56.5, -620688562], [56.5, 0]])
    );
    assert_eq!(value["match"], 9000002);
    assert_eq!(value["units"][0]["type"], 4);
    assert_eq!(value["units"][1]["carried"], json!([[10.5, 40.5, 20]]));
    assert_eq!(value["deaths"][0], json!([65.0, 0, 21]));
    assert_eq!(value["ammo"]["5"]["kind"], "missile");
    assert_eq!(value["control"][1]["owner"], serde_json::Value::Null);
    assert_eq!(value["zoneCount"], 5);
    assert!(value.get("hasRadarTelemetry").is_none());
    assert!(value["units"][0].get("radar").is_none());
}

fn radar_command(cmd_id: u64, data: &[u8]) -> Vec<u8> {
    let mut cmd = Vec::new();
    int(1, cmd_id, &mut cmd);
    bytes(2, data, &mut cmd);
    cmd
}

type SyncProp<'a> = (u8, Option<[u8; 2]>, &'a [u8]);

/// 构造 0xd1 0x00（NetworkUnitValuesSync）同步批次：(net_id, [(prop_id, ext_2b, blob)])。
fn unit_sync(entries: &[(i64, &[SyncProp<'_>])]) -> Vec<u8> {
    let mut body = Vec::new();
    varint(entries.len() as u64, &mut body);
    for (net, props) in entries {
        varint(zigzag(*net), &mut body);
        varint(props.len() as u64, &mut body);
        for (prop_id, ext, blob) in *props {
            body.push(*prop_id);
            if let Some(ext) = ext {
                body.extend_from_slice(ext);
            }
            varint(blob.len() as u64, &mut body);
            body.extend_from_slice(blob);
        }
    }
    sized(&[0xd1, 0x00], &body)
}

#[test]
fn radar_switch_d1_decodes_commands_skips_extended_props_and_deduplicates() {
    let mut s = stream();
    let non_radar = radar_command(9, &[0x01]);
    let mobile_on = radar_command(22, &[0x01, 0x00]);
    let sam_on = radar_command(22, &[0x03]);
    let sam_off = radar_command(22, &[0x02]);
    let mobile_off = radar_command(22, &[0x00]);

    // 同一批次含 0xff 两字节扩展属性、非雷达命令、以及两个实体的雷达切换
    record(
        &mut s,
        ms(20),
        &unit_sync(&[
            (
                20,
                &[
                    (0xff, Some([0x00, 0xff]), &[1, 2, 3, 4]),
                    (0x0a, None, &non_radar),
                    (0x0a, None, &mobile_on),
                ],
            ),
            (30, &[(0x0a, None, &sam_on)]),
        ]),
    );
    // 连续相同状态（0x03 同样 bit0=1）去重；同一毫秒内的多次切换保留最后一条
    record(
        &mut s,
        ms(25),
        &unit_sync(&[(20, &[(0x0a, None, &sam_on)])]),
    );
    record(
        &mut s,
        ms(30),
        &unit_sync(&[(20, &[(0x0a, None, &mobile_off), (0x0a, None, &sam_off)])]),
    );
    record(
        &mut s,
        ms(30),
        &unit_sync(&[(30, &[(0x0a, None, &mobile_off)])]),
    );
    record(
        &mut s,
        ms(35),
        &unit_sync(&[(20, &[(0x0a, None, &sam_on)])]),
    );

    let tmp = tempfile::tempdir().expect("临时目录");
    let path = tmp.path().join("radar.replay.zip");
    {
        let mut zip = ZipWriter::new(File::create(&path).expect("文件"));
        let model = json!({
            "Id": MATCH, "ClientVersion": "1.3.0.1", "Duration": 120.0, "WinnerTeam": 1,
            "Details": {
                "FightStatistic": {"StartTime": START, "TotalObjectiveZonesCount": 5, "Data": {
                    "11": {"UnitData": {"20": {"SpawnTime": START + 10, "Cost": "0"}, "21": {"SpawnTime": START + 10}}},
                    "12": {"UnitData": {"30": {"SpawnTime": START + 12}}}}},
                "UnitInfos": [{"UnitId": 3, "Options": [471], "Cost": 90}, {"UnitId": 60, "Cost": 45}, {"UnitId": 9}],
                "Units": {"20": {"ClientId": 11, "InfoIndex": 0}, "21": {"ClientId": 11, "InfoIndex": 1},
                          "30": {"ClientId": 12, "InfoIndex": 2}},
                "UnitDeaths": []
            }
        });
        for (name, data) in [
            (
                "manifest.json",
                json!({"formatVersion": 1, "replayModelPath": "model.json", "metadataPath": "meta.json",
                       "playersPath": "players.json", "streamPath": "stream.bin"})
                .to_string()
                .into_bytes(),
            ),
            ("model.json", model.to_string().into_bytes()),
            (
                "meta.json",
                json!({"mapSceneName": "Testland", "mapName": "Testland", "matchDurationSeconds": 118.0})
                    .to_string()
                    .into_bytes(),
            ),
            (
                "players.json",
                json!({"players": [{"id": 11, "name": "Ash", "teamSide": "Alpha"},
                                   {"id": 12, "name": "Birch", "teamSide": "Bravo"}]})
                    .to_string()
                    .into_bytes(),
            ),
            ("stream.bin", s),
        ] {
            zip.start_file(name, SimpleFileOptions::default())
                .expect("成员");
            zip.write_all(&data).expect("内容");
        }
        zip.finish().expect("ZIP");
    }

    let parsed = build(&path, MATCH).expect("含雷达遥测的场景");
    assert_eq!(parsed.has_radar_telemetry, Some(true));
    assert_eq!(
        parsed.units[0].radar.as_deref(),
        Some(&[20.5, 1.0, 30.5, 0.0, 35.5, 1.0][..])
    );
    assert!(parsed.units[1].radar.is_none());
    assert_eq!(
        parsed.units[2].radar.as_deref(),
        Some(&[20.5, 1.0, 30.5, 0.0][..])
    );
    let value = serde_json::to_value(&parsed).expect("JSON");
    assert_eq!(value["hasRadarTelemetry"], true);
    assert_eq!(
        value["units"][0]["radar"],
        json!([20.5, 1.0, 30.5, 0.0, 35.5, 1.0])
    );
    assert!(value["units"][1].get("radar").is_none());
}

#[test]
fn rejects_other_matches_and_broken_archives() {
    let tmp = tempfile::tempdir().expect("临时目录");
    let path = tmp.path().join("fight.replay.zip");
    archive(&path, MatchId(42));
    assert!(build(&path, MATCH).expect_err("别的对局").contains("42"));
    fs_write(&path, b"partial");
    assert!(build(&path, MATCH).is_err());
    assert!(Reader::new(&[0x08]).fields().is_err(), "截断的字段");
    assert!(sized_packet(&[0xd4, 0x00, 5, 0, 1], 2).is_err(), "长度不符");
}

fn fs_write(path: &Path, data: &[u8]) {
    std::fs::write(path, data).expect("写入");
}
