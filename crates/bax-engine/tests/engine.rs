//! 引擎的端到端测试：真实的日志文件、本地模拟的 BATrace、手动拨动的时钟。

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bax_batrace::{ClientConfig, ErrorKind};
use bax_core::{
    BattleClock, ClockSource, LogEvent, MatchId, Phase, PlayerId, ReminderOutcome, ReminderRule,
    RoomKind, RoomStatus, RosterEntry, Team, Timestamp, Tracker,
};
use bax_engine::{
    CommandError, Engine, EngineConfig, FetchState, ManualClock, PlayerView, ReportState, Snapshot,
};
use bax_gamelog::{LogTime, LogZone};
use bax_store::{ProfileUpdate, Relation, Store};
use wiremock::matchers::{method, path, query_param};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const LOG_FILE: &str = "Gamelog__2026_11_16__18_51.log";
const UTC: LogZone = LogZone::Fixed { offset_seconds: 0 };
const ME: u64 = 500;

/// 按玩家 ID 生成资料：名字 `API-<id>`，ELO 为 1000 + ID。
#[derive(Debug, Clone, Default)]
struct ProfileResponder {
    delay: Duration,
}

impl Respond for ProfileResponder {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let id: u64 = request
            .url
            .query_pairs()
            .find(|(k, _)| k == "stbid")
            .and_then(|(_, v)| v.parse().ok())
            .unwrap_or(0);
        let body = serde_json::json!({
            "info": {
                "id": id,
                "name": format!("API-{id}"),
                "level": 10,
                "rating": 1000.0 + id as f64,
                "rank": 5,
                "ratingGames": 20
            },
            "statInfo": {
                "fightsCountRt": 20,
                "winCountRt": 12,
                "lossCountRt": 8,
                "leaveCountRt": 0,
                "unitsKilledCountRt": 300,
                "unitsLostCountRt": 200
            },
            "last_fights_data": []
        });
        ResponseTemplate::new(200)
            .set_body_raw(body.to_string(), "application/json")
            .set_delay(self.delay)
    }
}

struct Fixture {
    dir: tempfile::TempDir,
    logs: PathBuf,
    server: MockServer,
    clock: ManualClock,
}

impl Fixture {
    async fn new() -> Fixture {
        let dir = tempfile::tempdir().expect("临时目录");
        let logs = dir.path().join("GameLogs");
        std::fs::create_dir_all(&logs).expect("建日志目录");
        Fixture {
            dir,
            logs,
            server: MockServer::start().await,
            clock: ManualClock::new(ts("18:55:00.000")),
        }
    }

    async fn serve_profiles(&self) {
        Mock::given(method("GET"))
            .and(path("/api/players/info"))
            .respond_with(ProfileResponder::default())
            .mount(&self.server)
            .await;
    }

    fn store_path(&self) -> PathBuf {
        bax_engine::store_path(self.dir.path())
    }

    fn config(&self) -> EngineConfig {
        let mut config = EngineConfig::new(self.dir.path());
        config.log_dir = Some(self.logs.clone());
        config.api = ClientConfig {
            upstream: None,
            base_url: self.server.uri(),
            timeout: Duration::from_secs(3),
            player_info_timeout: Duration::from_secs(3),
            ..ClientConfig::default()
        };
        config.log_zone = UTC;
        config.log_poll_interval = Duration::from_millis(20);
        config.tick_interval = Duration::from_millis(20);
        config.retry_delays = vec![Duration::from_secs(5)];
        config
    }

    fn start(&self) -> Engine {
        self.start_with(self.config())
    }

    fn start_with(&self, config: EngineConfig) -> Engine {
        Engine::start(config, Arc::new(self.clock.clone())).expect("引擎启动")
    }

    fn append(&self, text: &str) {
        append_to(&self.logs.join(LOG_FILE), text);
    }

    /// 每名玩家被请求了几次，按 ID 排序。
    async fn requests(&self) -> Vec<(u64, usize)> {
        let mut counts = std::collections::BTreeMap::new();
        for request in self.server.received_requests().await.unwrap_or_default() {
            if request.url.path() != "/api/players/info" {
                continue;
            }
            let id: u64 = request
                .url
                .query_pairs()
                .find(|(k, _)| k == "stbid")
                .and_then(|(_, v)| v.parse().ok())
                .unwrap_or(0);
            *counts.entry(id).or_default() += 1;
        }
        counts.into_iter().collect()
    }
}

fn append_to(path: &Path, text: &str) {
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("打开日志");
    file.write_all(text.as_bytes()).expect("写入日志");
}

/// 2026-11-16 当天的时刻，按 UTC 换算。
fn ts(time: &str) -> Timestamp {
    LogTime::parse_bracketed(&format!("[2026-11-16 {time}]"))
        .expect("合法时间")
        .to_utc(UTC)
}

fn rec(time: &str, message: &str) -> String {
    format!("[2026-11-16 {time}]\n{message}\n\n")
}

fn entered(id: u64, room: &str, status: &str, time: &str) -> String {
    rec(
        time,
        &format!(
            "Log: [NET_ROOM] Network lifecycle | Stage=Game | Action=Entered | Route=Direct | RoomType={room} | FightId={id} | Status={status}"
        ),
    )
}

fn waiting_room(id: u64, time: &str) -> String {
    entered(id, "WaitingRoom", "WaitClients", time)
        + &rec(
            time,
            &format!("Log: [NET_ROOM] WaitingRoom entered, fight id: {id}"),
        )
}

fn early_client(id: u64, name: &str, time: &str) -> String {
    rec(
        time,
        &format!("Log: Room: (WaitingRoom|1), Client: ({name}|{id})"),
    )
}

fn player_list(time: &str, roster: &[(u64, &str, &str)]) -> String {
    let mut text = format!("[2026-11-16 {time}]\nLog: Player list: \n");
    for (id, name, team) in roster {
        text += &format!("ID: {id}, Name: {name}, Team: {team}\n");
    }
    text + "\n"
}

fn game_room(id: u64, time: &str, roster: &[(u64, &str, &str)]) -> String {
    rec(
        time,
        "Log: Start loading battle... map: Airport, scenario: - Airport_network",
    ) + &rec(
        time,
        &format!("Log: FID:{id} v1.2.2.1 - Me (2026-11-17 02:52)"),
    ) + &entered(id, "GameRoom", "WaitClients", time)
        + &player_list(time, roster)
}

fn scenario_loaded(time: &str) -> String {
    rec(time, "Log: Scenario controller loaded")
}

fn match_ended(id: u64, time: &str) -> String {
    rec(
        time,
        &format!(
            "Log: [NET_ROOM] Network traffic history | Cause=MatchEnded | FightId={id} | Samples=27"
        ),
    )
}

const ROSTER: [(u64, &str, &str); 4] = [
    (101, "Ash", "Alpha"),
    (102, "", "Alpha"),
    (201, "Dune", "Bravo"),
    (ME, "Me", "Bravo"),
];

fn finished_match(id: u64) -> String {
    waiting_room(id, "18:52:05.318")
        + &game_room(id, "18:53:01.979", &ROSTER)
        + &scenario_loaded("18:53:33.861")
        + &match_ended(id, "19:06:20.100")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connecting_names_search_once_and_official_roster_replaces_provisional_players() {
    use bax_engine::NameStatus;
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    // 同名的第二个 ID 有三场已知同队记录。
    for prior in 8_000_001..=8_000_003 {
        fx.append(
            &(waiting_room(prior, "17:00:00.000")
                + &game_room(
                    prior,
                    "17:01:00.000",
                    &[(712, "Echo", "Bravo"), (ME, "Me", "Bravo")],
                )
                + &match_ended(prior, "17:20:00.000")),
        );
    }
    for (name, hits) in [
        ("Sora & 桜", vec![(707, "Sora & 桜"), (708, "Sora & 桜 2")]),
        ("Echo", vec![(711, "Echo"), (712, "Echo")]),
        ("Moss", vec![(722, "Mossy")]),
        ("730", vec![(731, "730th"), (730, "Larch")]),
    ] {
        Mock::given(method("GET"))
            .and(path("/api/players/search"))
            .and(query_param("q", name))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "count": 51, "players": hits.iter().map(|(id, n)|
                    serde_json::json!({"id": id, "name": n, "level": 33})).collect::<Vec<_>>()
            })))
            .expect(1)
            .mount(&fx.server)
            .await;
    }
    fx.append(
        &(waiting_room(9000001, "18:52:05.000")
            + &entered(9000001, "GameRoom", "WaitClients", "18:53:00.000")),
    );
    let engine = fx.start();
    wait_for(&engine, "等待客户端", |s| s.log.ready).await;
    for name in ["Echo", "Sora & 桜", "Moss", "730", "Sora & 桜"] {
        fx.append(&rec("18:53:05.000", &format!("Log: Client name - {name}")));
    }
    let found = wait_for(&engine, "昵称搜索完成", |s| {
        is_current_profile(s, 707)
            && is_current_profile(s, 730)
            && s.current.as_ref().is_some_and(|m| {
                m.inferred_teammates == [PlayerId(712)]
                    && m.pending_names.get("Moss") == Some(&NameStatus::Missing)
            })
    })
    .await;
    let m = found.current.as_ref().expect("当前对局");
    assert_eq!(m.players.len(), 3);
    assert!(m.players.iter().all(|p| p.team.is_none()));
    assert_eq!(m.pending_names.len(), 1);
    // 当随后日志明确给出另一同名账号，当场纠正，不必等到正式名单。
    fx.append(&rec(
        "18:53:10.000",
        "Log: Room: (GameRoom|1), Client: (Echo|711)",
    ));
    wait_for(&engine, "房间 ID 纠正同名结果", |s| {
        s.current.as_ref().is_some_and(|m| {
            m.players.iter().any(|p| p.id == PlayerId(711))
                && !m.players.iter().any(|p| p.id == PlayerId(712))
                && m.inferred_teammates.is_empty()
        })
    })
    .await;
    fx.append(&player_list("18:53:34.000", &ROSTER));
    let official = wait_for(&engine, "正式名单取代推测", |s| {
        s.current.as_ref().is_some_and(|m| m.roster_known)
    })
    .await;
    let m = official.current.as_ref().expect("当前对局");
    assert!(
        m.pending_names.is_empty()
            && m.inferred_parties.is_empty()
            && m.inferred_teammates.is_empty()
    );
    assert!(!m.players.iter().any(|p| p.id == PlayerId(707)));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn connecting_player_keeps_batrace_identity_when_profile_is_unavailable() {
    let fx = Fixture::new().await;
    Mock::given(path("/api/players/search"))
        .and(query_param("q", "Birch"))
        .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
            "count": 1, "players": [{"id": 707, "name": "Birch", "level": 33}]
        })))
        .expect(1)
        .mount(&fx.server)
        .await;
    fx.append(
        &(waiting_room(9000001, "18:52:05.000")
            + &entered(9000001, "GameRoom", "WaitClients", "18:53:00.000")
            + &rec("18:53:05.000", "Log: Client name - Birch")),
    );
    let engine = fx.start();
    let snap = wait_for(&engine, "BATrace 身份保留", |s| {
        s.current.as_ref().is_some_and(|m| {
            m.players.iter().any(|p| {
                p.id == PlayerId(707) && matches!(p.fetch, bax_engine::FetchState::Failed { .. })
            })
        })
    })
    .await;
    let m = snap.current.as_ref().expect("当前对局");
    assert!(m.pending_names.is_empty());
    assert_eq!(m.players[0].name.as_deref(), Some("Birch"));
    assert_eq!(
        m.players[0].profile.as_ref().and_then(|p| p.level),
        Some(33)
    );
    assert!(!m.players[0].profile_current);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn watching_a_replay_changes_the_overlay_but_preserves_the_live_match() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9000001));
    let engine = fx.start();
    let before = wait_for(&engine, "实战补读结束", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    let header = "Log: [NET_ROOM] Network lifecycle | Stage=Game | Action=Entered | ServerIp=unknown | ServerPort=0 | ConnectionIp=unknown | ConnectionPort=0 | RoomType=GameRoom | FightId=8000000 | Status=DeploymentPhase";
    let start = rec("19:20:00.000", header)
        + &rec("19:20:01.000", "Log: Start loading battle... map: Baltiisk")
        + &player_list(
            "19:20:02.000",
            &[
                (81, "Birch", "Bravo"),
                (82, "Ash", "Alpha"),
                (2147483647, "Replay Spectator", "Spectators"),
            ],
        );
    fx.append(&start);
    let playing = wait_for(&engine, "切换回放", |s| s.replay.is_some()).await;
    let r = playing.replay.as_ref().expect("已解析回放");
    assert_eq!(r.match_id, MatchId(8000000));
    assert_eq!(r.map.as_deref(), Some("Baltiisk"));
    assert_eq!(r.players.len(), 2);
    assert_eq!(playing.current, before.current);
    assert!(fx.requests().await.is_empty());
    fx.append(&rec("19:20:11.000", "Log: [NET_ROOM] GameRoom exited"));
    let after = wait_for(&engine, "退出回放", |s| {
        s.revision > playing.revision && s.replay.is_none()
    })
    .await;
    assert_eq!(after.current, before.current);
    let store = Store::open(&fx.store_path()).expect("测试数据库");
    assert!(
        store
            .match_record(MatchId(8000000))
            .expect("查询回放记录")
            .is_none()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn replay_playback_and_anonymous_lobby_do_not_fetch_or_archive_players() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    let playback = rec(
        "18:50:00.000",
        "Log: [NET_ROOM] Network lifecycle | Stage=Game | Action=Entered | ServerIp=unknown | ServerPort=0 | ConnectionIp=unknown | ConnectionPort=0 | RoomType=GameRoom | FightId=8000000 | Status=DeploymentPhase",
    ) + &rec("18:50:00.010", "Log: GameRoom entered, fight id: 8000000")
        + &scenario_loaded("18:50:10.000")
        + &player_list(
            "18:50:10.010",
            &[
                (88, "Guest", "Alpha"),
                (2147483647, "Replay Spectator", "Spectators"),
            ],
        )
        + &match_ended(8000000, "18:51:00.000");
    fx.append(
        &(rec(
            "18:49:00.000",
            "Log: BrokenArrow startup info:\nVersion: 1.3.0",
        ) + &playback),
    );
    let engine = fx.start();
    let snap = wait_for(&engine, "回放补读", |s| s.log.ready).await;
    assert!(snap.current.is_none() && snap.alert.is_none());
    fx.append(
        &(playback.clone()
            + &waiting_room(9000001, "18:52:05.000")
            + &early_client(77, "Unused", "18:52:06.000")
            + &rec("18:52:07.000", "Log: Deck set to: Test Deck")),
    );
    let snap = wait_for(&engine, "匿名选卡", |s| {
        s.current
            .as_ref()
            .is_some_and(|m| m.deck.as_deref() == Some("Test Deck"))
    })
    .await;
    assert!(snap.current.as_ref().expect("当前比赛").players.is_empty());
    assert!(fx.requests().await.is_empty());
    fx.append(
        &(rec("18:52:59.000", "Log: Start loading battle... map: Airport")
            + &early_client(101, "Ash", "18:53:00.000")
            + &entered(9000001, "GameRoom", "WaitClients", "18:53:01.000")
            + &rec("18:53:02.000", "Log: Client name - Dune")
            + &rec("18:53:03.000", "Log: Client name - Dune")),
    );
    let snap = wait_for(&engine, "加载中的昵称和资料", |s| {
        is_current_profile(s, 101)
            && s.current
                .as_ref()
                .is_some_and(|m| m.connecting_names == ["Dune"])
    })
    .await;
    let m = snap.current.as_ref().expect("当前比赛");
    assert_eq!(m.phase, Phase::Loading);
    assert!(!m.roster_known && m.clock.is_none());
    assert_eq!(m.players.len(), 1);
    assert_eq!(m.players[0].team, None);
    assert_eq!(fx.requests().await, vec![(101, 1)]);
    let store = Store::open(&fx.store_path()).expect("打开长期库");
    assert!(
        store
            .match_players(m.match_id)
            .expect("参赛记录")
            .is_empty()
    );
    // 先有场景时钟，后有名单，名单内每个玩家仍只请求一次。
    fx.append(
        &(scenario_loaded("18:53:33.000")
            + &player_list("18:53:34.000", &ROSTER)
            + &player_list("18:53:35.000", &ROSTER)),
    );
    let snap = wait_for(&engine, "正式名单与时钟", |s| {
        ROSTER.iter().all(|(id, _, _)| is_current_profile(s, *id))
    })
    .await;
    assert!(
        snap.current
            .as_ref()
            .expect("正式名单")
            .connecting_names
            .is_empty()
    );
    assert_eq!(
        snap.current
            .as_ref()
            .expect("比赛")
            .clock
            .expect("计时")
            .start_at,
        ts("18:54:33.000")
    );
    let exit = rec(
        "19:06:20.100",
        "Log: [NET_ROOM] Network lifecycle | Stage=Game | Action=Exited | Cause=MatchEnded | RoomType=GameRoom | FightId=9000001 | Status=End",
    );
    fx.append(
        &(exit
            + &playback
            + &rec(
                "19:07:00.000",
                "Log: [NET_ROOM] WaitingRoom entered, fight id: 9000002",
            )),
    );
    wait_for(&engine, "下一场实战", |s| {
        s.current
            .as_ref()
            .is_some_and(|m| m.match_id == MatchId(9000002))
    })
    .await;
    assert_eq!(
        fx.requests().await,
        vec![(101, 1), (102, 1), (201, 1), (ME, 1)]
    );
    let history = engine.match_history(10, 0).await.expect("历史");
    assert!(history.iter().all(|m| m.match_id != MatchId(8000000)));
    assert!(
        history
            .iter()
            .any(|m| m.match_id == MatchId(9000001) && m.phase == Phase::Ended)
    );
    engine.shutdown().await;
}

async fn wait_for(
    engine: &Engine,
    what: &str,
    predicate: impl Fn(&Snapshot) -> bool,
) -> Arc<Snapshot> {
    let mut rx = engine.subscribe();
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    loop {
        let snapshot = rx.borrow_and_update().clone();
        if predicate(&snapshot) {
            return snapshot;
        }
        if tokio::time::timeout_at(deadline, rx.changed())
            .await
            .is_err()
        {
            panic!("等待超时：{what}\n最后的快照：{snapshot:#?}");
        }
    }
}

fn player(snapshot: &Snapshot, id: u64) -> Option<&PlayerView> {
    snapshot
        .current
        .as_ref()?
        .players
        .iter()
        .find(|p| p.id == PlayerId(id))
}

fn is_current_profile(snapshot: &Snapshot, id: u64) -> bool {
    player(snapshot, id).is_some_and(|p| p.profile_current)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn backfill_of_a_finished_match_makes_no_requests() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));

    let engine = fx.start();
    let snapshot = wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    let m = snapshot.current.as_ref().expect("有当前比赛");
    assert_eq!(m.match_id, MatchId(9_000_001));
    assert_eq!(m.phase, Phase::Ended);
    assert!(m.roster_known);
    assert_eq!(m.map.as_deref(), Some("Airport"));
    assert_eq!(m.self_team, Some(Team::Bravo));
    let names: Vec<Option<&str>> = m.players.iter().map(|p| p.name.as_deref()).collect();
    assert_eq!(names, vec![Some("Ash"), None, Some("Dune"), Some("Me")]);
    assert!(m.players.iter().all(|p| p.fetch == FetchState::Idle));
    assert_eq!(snapshot.self_id, Some(PlayerId(ME)));
    assert!(
        snapshot
            .log
            .file
            .as_deref()
            .is_some_and(|f| f.ends_with(LOG_FILE))
    );

    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(fx.requests().await.is_empty(), "已经结束的历史比赛不发请求");
    engine.shutdown().await;

    let store = Store::open(&fx.store_path()).expect("打开长期库");
    let record = store
        .match_record(MatchId(9_000_001))
        .expect("读取")
        .expect("比赛已记录");
    assert_eq!(record.phase, Phase::Ended);
    assert_eq!(
        store.setting::<PlayerId>("self.playerId").expect("读取"),
        Some(PlayerId(ME)),
        "记住了本机玩家"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_live_match_fetches_each_player_once() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    let engine = fx.start();
    wait_for(&engine, "空目录补读完成", |s| s.log.ready).await;

    // 等待室里先到的两个人立即开始查
    fx.append(
        &(waiting_room(9_000_001, "18:52:05.318")
            + &early_client(101, "Ash", "18:52:20.000")
            + &early_client(201, "Dune", "18:52:21.000")),
    );
    let snapshot = wait_for(&engine, "先到的玩家查完", |s| {
        is_current_profile(s, 101) && is_current_profile(s, 201)
    })
    .await;
    let m = snapshot.current.as_ref().expect("有当前比赛");
    assert!(!m.roster_known);
    assert_eq!(m.phase, Phase::WaitingRoom);

    // 名单到了，只补查剩下的人
    fx.append(&(game_room(9_000_001, "18:53:01.979", &ROSTER) + &scenario_loaded("18:53:33.861")));
    let snapshot = wait_for(&engine, "全部玩家查完并进入对局", |s| {
        ROSTER.iter().all(|(id, _, _)| is_current_profile(s, *id))
            && s.current
                .as_ref()
                .is_some_and(|m| m.phase == Phase::InBattle)
    })
    .await;
    assert_eq!(
        fx.requests().await,
        vec![(101, 1), (102, 1), (201, 1), (ME, 1)],
        "每人只查一次"
    );

    let m = snapshot.current.as_ref().expect("有当前比赛");
    assert_eq!(
        m.clock,
        Some(BattleClock {
            start_at: ts("18:54:33.861"),
            source: ClockSource::LogEstimate
        })
    );
    let ash = player(&snapshot, 101).expect("有 Ash");
    assert_eq!(ash.name.as_deref(), Some("API-101"), "接口资料里的名字优先");
    assert_eq!(ash.log_name.as_deref(), Some("Ash"));
    assert_eq!(ash.team, Some(Team::Alpha));
    let profile = ash.profile.as_ref().expect("有资料");
    assert_eq!(profile.rating, Some(1101.0));
    assert_eq!(
        profile.ranked.as_ref().and_then(|r| r.win_rate),
        Some(12.0 / 20.0)
    );
    assert_eq!(ash.encounters.total, 0);

    let nameless = player(&snapshot, 102).expect("有空名字的玩家");
    assert_eq!(nameless.log_name, None);
    assert_eq!(
        nameless.name.as_deref(),
        Some("API-102"),
        "空名字由接口资料补全"
    );

    assert!(player(&snapshot, ME).is_some_and(|p| p.is_self));
    let alpha = &m.teams[0];
    assert_eq!(alpha.team, Team::Alpha);
    assert_eq!((alpha.players, alpha.rated), (2, 2));
    assert_eq!(alpha.average_rating, Some(1101.5));
    assert_eq!(snapshot.api.in_flight, 0);
    assert_eq!(snapshot.api.last_error, None);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cached_profiles_show_first_and_failures_are_retried() {
    let fx = Fixture::new().await;
    {
        let mut store = Store::open(&fx.store_path()).expect("建库");
        store
            .save_profile(
                &ProfileUpdate {
                    id: PlayerId(101),
                    name: Some("Old Ash".into()),
                    steam_id: None,
                    level: Some(9),
                    rating: Some(1500.0),
                    rank: None,
                    rating_games: None,
                    raw_json: r#"{"info":{"id":101,"name":"Old Ash","level":9,"rating":1500}}"#
                        .into(),
                },
                ts("12:00:00.000"),
            )
            .expect("写入旧资料");
    }
    Mock::given(method("GET"))
        .and(path("/api/players/info"))
        .and(query_param("stbid", "101"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&fx.server)
        .await;
    fx.serve_profiles().await;

    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| s.log.ready).await;
    fx.append(
        &(waiting_room(9_000_001, "18:52:05.318")
            + &game_room(
                9_000_001,
                "18:53:01.979",
                &[(101, "Ash", "Alpha"), (201, "Dune", "Bravo")],
            )),
    );

    let snapshot = wait_for(&engine, "第一次请求失败", |s| {
        player(s, 101).is_some_and(|p| matches!(p.fetch, FetchState::Failed { .. }))
    })
    .await;
    let ash = player(&snapshot, 101).expect("有 Ash");
    assert_eq!(
        ash.fetch,
        FetchState::Failed {
            kind: ErrorKind::Server,
            retry_at: Some(ts("18:55:05.000"))
        }
    );
    // 失败期间照样显示以前的资料，并标明不是这场比赛取得的
    assert_eq!(ash.profile.as_ref().and_then(|p| p.rating), Some(1500.0));
    assert_eq!(ash.name.as_deref(), Some("Old Ash"));
    assert!(!ash.profile_current);
    assert_eq!(
        snapshot.api.last_error.as_ref().map(|e| e.kind),
        Some(ErrorKind::Server)
    );

    fx.clock.advance_millis(5_000);
    let snapshot = wait_for(&engine, "重试成功", |s| is_current_profile(s, 101)).await;
    let ash = player(&snapshot, 101).expect("有 Ash");
    assert_eq!(ash.profile.as_ref().and_then(|p| p.rating), Some(1101.0));
    assert_eq!(ash.fetch, FetchState::Idle);
    assert_eq!(snapshot.api.last_error, None);
    assert_eq!(fx.requests().await, vec![(101, 2), (201, 1)]);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn results_for_a_previous_match_do_not_leak_into_the_next() {
    let fx = Fixture::new().await;
    Mock::given(method("GET"))
        .and(path("/api/players/info"))
        .and(query_param("stbid", "101"))
        .respond_with(ProfileResponder {
            delay: Duration::from_millis(700),
        })
        .with_priority(1)
        .mount(&fx.server)
        .await;
    fx.serve_profiles().await;

    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| s.log.ready).await;
    fx.append(
        &(waiting_room(9_000_001, "18:52:05.318")
            + &game_room(
                9_000_001,
                "18:53:01.979",
                &[(101, "Ash", "Alpha"), (ME, "Me", "Bravo")],
            )),
    );
    wait_for(&engine, "慢请求已发出", |s| {
        player(s, 101).is_some_and(|p| p.fetch == FetchState::Fetching)
    })
    .await;

    // 慢请求还没回来，下一场就开始了
    fx.append(
        &(waiting_room(9_000_002, "18:54:00.000")
            + &game_room(
                9_000_002,
                "18:54:30.000",
                &[(201, "Dune", "Alpha"), (ME, "Me", "Bravo")],
            )),
    );
    wait_for(&engine, "第二场的玩家查完", |s| {
        s.current
            .as_ref()
            .is_some_and(|m| m.match_id == MatchId(9_000_002))
            && is_current_profile(s, 201)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(900)).await;

    let snapshot = engine.snapshot();
    let m = snapshot.current.as_ref().expect("有当前比赛");
    assert_eq!(m.match_id, MatchId(9_000_002));
    let ids: Vec<u64> = m.players.iter().map(|p| p.id.get()).collect();
    assert_eq!(ids, vec![201, ME], "上一场的结果不会出现在这一场");
    assert_eq!(snapshot.api.in_flight, 0);
    engine.shutdown().await;

    let store = Store::open(&fx.store_path()).expect("打开长期库");
    let ash = store.player(PlayerId(101)).expect("读取").expect("有记录");
    assert!(ash.fetched_at.is_some(), "迟到的结果照样保存");
    assert_eq!(ash.rating, Some(1101.0));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_rejoin_after_restart_restores_the_saved_clock() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    let id = MatchId(9_000_001);

    // 上一次运行时记下的比赛
    let saved = {
        let mut tracker = Tracker::default();
        let roster = vec![
            RosterEntry {
                id: PlayerId(101),
                name: Some("Ash".into()),
                team: Team::Alpha,
            },
            RosterEntry {
                id: PlayerId(ME),
                name: Some("Me".into()),
                team: Team::Bravo,
            },
        ];
        tracker.apply(
            ts("18:52:05.318"),
            &LogEvent::RoomEntered {
                room: RoomKind::WaitingRoom,
                match_id: id,
                status: Some(RoomStatus::WaitClients),
            },
        );
        tracker.apply(
            ts("18:52:52.324"),
            &LogEvent::LoadingStarted {
                map: "Airport".into(),
                scenario: None,
            },
        );
        tracker.apply(
            ts("18:53:01.979"),
            &LogEvent::RoomEntered {
                room: RoomKind::GameRoom,
                match_id: id,
                status: Some(RoomStatus::WaitClients),
            },
        );
        tracker.apply(
            ts("18:53:01.979"),
            &LogEvent::PlayerList { players: roster },
        );
        tracker.apply(ts("18:53:33.861"), &LogEvent::ScenarioLoaded);
        let state = tracker.current().expect("有比赛");
        let mut store = Store::open(&fx.store_path()).expect("建库");
        store.record_match(state).expect("记录");
        state.clock.expect("有计时基准")
    };

    // 游戏崩溃重启，新日志里只有重连
    fx.clock.set(ts("19:01:00.000"));
    fx.append(
        &(rec("18:59:00.000", "Log: Start reconnect to battle")
            + &entered(9_000_001, "WaitingRoom", "InProcess", "18:59:01.000")
            + &rec(
                "18:59:01.000",
                "Log: Start loading battle... map: Airport, scenario: - Airport_network",
            )
            + &scenario_loaded("18:59:08.000")
            + &entered(9_000_001, "GameRoom", "InProcess", "18:59:08.000")
            + &player_list(
                "18:59:08.000",
                &[(101, "Ash", "Alpha"), (ME, "Me", "Bravo")],
            )),
    );

    let engine = fx.start();
    let snapshot = wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    let m = snapshot.current.as_ref().expect("有当前比赛");
    assert!(m.rejoined);
    assert_eq!(m.phase, Phase::InBattle);
    assert_eq!(m.clock, Some(saved), "沿用上次记下的计时基准");

    // 补读结束时比赛仍在进行：刷新玩家资料
    wait_for(&engine, "刷新玩家资料", |s| {
        is_current_profile(s, 101) && is_current_profile(s, ME)
    })
    .await;
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn switching_log_dirs_resets_the_match_and_is_remembered() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));
    let other = fx.dir.path().join("OtherLogs");
    std::fs::create_dir_all(&other).expect("建目录");
    append_to(&other.join(LOG_FILE), &finished_match(9_000_002));

    let engine = fx.start();
    wait_for(&engine, "读到第一个目录的比赛", |s| {
        s.current
            .as_ref()
            .is_some_and(|m| m.match_id == MatchId(9_000_001))
    })
    .await;

    assert!(
        engine
            .set_log_dir(Some(other.join("missing")))
            .await
            .is_err()
    );
    assert_eq!(
        engine.snapshot().current.as_ref().map(|m| m.match_id),
        Some(MatchId(9_000_001))
    );
    engine
        .set_log_dir(Some(other.clone()))
        .await
        .expect("引擎在运行");
    let snapshot = wait_for(&engine, "读到第二个目录的比赛", |s| {
        s.log.ready
            && s.current
                .as_ref()
                .is_some_and(|m| m.match_id == MatchId(9_000_002))
    })
    .await;
    let other_text = other.to_string_lossy().into_owned();
    assert_eq!(snapshot.log.dir.as_deref(), Some(other_text.as_str()));
    engine.shutdown().await;

    // 下次启动不指定目录时，用记住的那个
    let mut config = fx.config();
    config.log_dir = None;
    let engine = fx.start_with(config);
    let snapshot = wait_for(&engine, "重启后读到记住的目录", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    assert_eq!(snapshot.log.dir.as_deref(), Some(other_text.as_str()));
    assert_eq!(
        snapshot.current.as_ref().map(|m| m.match_id),
        Some(MatchId(9_000_002))
    );
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn selected_log_file_is_followed_and_remembered_independently_of_imports() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));
    let selected = fx.logs.join("选中的游戏日志.log");
    append_to(&selected, &finished_match(8_000_001));
    let engine = fx.start();
    engine
        .set_log_file(selected.clone())
        .await
        .expect("选择文件");
    let current = |s: &bax_engine::Snapshot, id| {
        s.log.ready
            && s.current
                .as_ref()
                .is_some_and(|m| m.match_id == MatchId(id))
    };
    wait_for(&engine, "读取选中的文件", |s| current(s, 8_000_001)).await;

    let outside = fx.dir.path().join("历史副本.log");
    append_to(&outside, &finished_match(7_000_001));
    let summary = engine
        .import_log_files(vec![outside.clone(), selected.clone()])
        .await
        .expect("导入选定文件");
    assert_eq!((summary.files, summary.matches, summary.failed), (2, 2, 0));
    let again = engine
        .import_log_files(vec![outside, fx.dir.path().join("不存在.log")])
        .await
        .expect("部分成功");
    assert_eq!((again.files, again.matches, again.failed), (1, 1, 1));
    assert!(
        engine
            .set_log_file(fx.dir.path().join("不存在.log"))
            .await
            .is_err()
    );
    assert!(current(&engine.snapshot(), 8_000_001));
    append_to(&selected, &finished_match(8_000_002));
    wait_for(&engine, "继续监听文件追加", |s| {
        current(s, 8_000_002)
    })
    .await;
    engine.shutdown().await;

    let mut config = fx.config();
    config.log_dir = None;
    let engine = fx.start_with(config);
    let snapshot = wait_for(&engine, "重启恢复选中的文件", |s| {
        current(s, 8_000_002)
    })
    .await;
    assert_eq!(snapshot.log.selected_file.as_deref(), selected.to_str());
    engine
        .set_log_dir(Some(fx.logs.clone()))
        .await
        .expect("恢复目录");
    let snapshot = wait_for(&engine, "恢复按目录读取", |s| current(s, 9_000_001)).await;
    assert!(snapshot.log.selected_file.is_none());
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_missing_log_dir_is_reported_and_picked_up_once_created() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    let later = fx.dir.path().join("NotYet");
    let mut config = fx.config();
    config.log_dir = Some(later.clone());

    let engine = fx.start_with(config);
    let snapshot = wait_for(&engine, "报告目录不存在", |s| s.log.error.is_some()).await;
    assert!(!snapshot.log.ready);
    assert!(snapshot.current.is_none());

    std::fs::create_dir_all(&later).expect("建目录");
    append_to(&later.join(LOG_FILE), &finished_match(9_000_001));
    let snapshot = wait_for(&engine, "目录出现后读到比赛", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    assert_eq!(snapshot.log.error, None);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn refresh_command_refetches_everyone() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    assert!(fx.requests().await.is_empty());

    engine.refresh_players().await.expect("引擎在运行");
    wait_for(&engine, "刷新完成", |s| {
        ROSTER.iter().all(|(id, _, _)| is_current_profile(s, *id))
    })
    .await;
    assert_eq!(
        fx.requests().await,
        vec![(101, 1), (102, 1), (201, 1), (ME, 1)]
    );
    engine.shutdown().await;
}

fn rule(id: u32, at_secs: u32, label: &str) -> ReminderRule {
    ReminderRule {
        id,
        at_secs,
        label: label.to_owned(),
        enabled: true,
    }
}

/// 一场正在进行的比赛：场景加载完成于 18:53:33.861，开局时刻推算为 18:54:33.861。
fn match_in_progress(id: u64) -> String {
    waiting_room(id, "18:52:05.318")
        + &game_room(id, "18:53:01.979", &ROSTER)
        + &scenario_loaded("18:53:33.861")
}

#[tokio::test]
async fn shutdown_unblocks_a_full_backfill_queue() {
    let fx = Fixture::new().await;
    fx.append(&"[2026-11-16 18:53:00.000]\nLog: Start reconnect to battle\n\n".repeat(1400));
    let engine = fx.start();
    // 单线程测试运行时此刻不消费日志，让独立的读取线程先填满通道。
    std::thread::sleep(Duration::from_millis(100));
    tokio::time::timeout(Duration::from_secs(2), engine.shutdown())
        .await
        .expect("补读仍在发送时也能退出");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reminder_fires_once_and_not_again_after_a_restart() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&match_in_progress(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    engine
        .set_reminders(vec![rule(7, 120, "两分钟")])
        .await
        .expect("规则合法");
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.reminders.len(), 1);
    assert_eq!(snapshot.reminders[0].fire_at, Some(ts("18:56:33.861")));
    assert_eq!(snapshot.reminders[0].outcome, None);
    assert_eq!(snapshot.alert, None);

    fx.clock.set(ts("18:56:34.000"));
    let snapshot = wait_for(&engine, "到点提醒", |s| s.alert.is_some()).await;
    let alert = snapshot.alert.as_ref().expect("有提醒");
    assert_eq!(alert.seq, 1);
    assert_eq!(alert.rule_id, 7);
    assert_eq!(alert.label, "两分钟");
    assert_eq!(alert.match_id, MatchId(9_000_001));
    assert_eq!(snapshot.reminders[0].outcome, Some(ReminderOutcome::Fired));
    engine.shutdown().await;

    // 重启后补读同一场比赛：规则还在，已经提醒过的不再提醒
    let engine = fx.start();
    let snapshot = wait_for(&engine, "重启后补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    assert_eq!(snapshot.reminders[0].id, 7, "规则保存在长期库里");
    assert_eq!(snapshot.reminders[0].outcome, Some(ReminderOutcome::Fired));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(engine.snapshot().alert, None);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reminders_passed_before_bax_started_are_marked_missed() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    // 先在没有比赛的时候设好第 10 分钟的提醒；默认没有任何提醒
    let engine = fx.start();
    let snapshot = wait_for(&engine, "补读完成", |s| s.log.ready).await;
    assert!(snapshot.reminders.is_empty(), "默认不设提醒");
    engine
        .set_reminders(vec![rule(1, 600, "第 10 分钟")])
        .await
        .expect("规则合法");
    engine.shutdown().await;

    // 开局 20 分钟后才打开 BAX，第 10 分钟的提醒已经过去
    fx.append(&match_in_progress(9_000_001));
    fx.clock.set(ts("19:14:40.000"));
    let engine = fx.start();
    let snapshot = wait_for(&engine, "检查过提醒", |s| {
        s.reminders.first().is_some_and(|r| r.outcome.is_some())
    })
    .await;
    assert_eq!(snapshot.reminders[0].at_secs, 600);
    assert_eq!(snapshot.reminders[0].outcome, Some(ReminderOutcome::Missed));
    assert_eq!(snapshot.alert, None, "错过的不补发");
    engine.shutdown().await;
}

#[tokio::test]
async fn a_replacement_reminder_gets_its_own_outcome_after_restart() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&match_in_progress(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| s.log.ready).await;
    engine
        .set_reminders(vec![rule(7, 10, "旧版规则")])
        .await
        .expect("保存");
    wait_for(&engine, "旧规则已处理", |s| {
        s.reminders[0].outcome.is_some()
    })
    .await;
    engine.set_reminders(vec![]).await.expect("删除旧规则");
    engine.shutdown().await;
    let engine = fx.start();
    wait_for(&engine, "重新打开", |s| s.log.ready).await;
    let id = engine.reserve_reminder_id().await.expect("分配新编号");
    assert!(id > 7);
    engine
        .set_reminders(vec![rule(id, 120, "新规则")])
        .await
        .expect("保存新规则");
    fx.clock.set(ts("18:56:34.000"));
    let fired = wait_for(&engine, "新规则响铃", |s| {
        s.alert.as_ref().is_some_and(|a| a.rule_id == id)
    })
    .await;
    assert_eq!(fired.reminders[0].outcome, Some(ReminderOutcome::Fired));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn manual_calibration_moves_the_clock() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&match_in_progress(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;

    // 画面上显示开局 5 分钟整
    engine.calibrate(300_000).await.expect("比赛进行中");
    let snapshot = engine.snapshot();
    let clock = snapshot
        .current
        .as_ref()
        .and_then(|m| m.clock)
        .expect("有计时基准");
    assert_eq!(clock.source, ClockSource::Manual);
    assert_eq!(clock.start_at, ts("18:50:00.000"));

    // 比赛结束后不再接受校准
    fx.append(&match_ended(9_000_001, "18:55:30.000"));
    wait_for(&engine, "比赛结束", |s| {
        s.current.as_ref().is_some_and(|m| m.phase == Phase::Ended)
    })
    .await;
    let err = engine.calibrate(0).await.expect_err("应当拒绝");
    assert!(matches!(err, CommandError::Rejected(_)));
    engine.shutdown().await;

    let store = Store::open(&fx.store_path()).expect("打开长期库");
    let record = store
        .match_record(MatchId(9_000_001))
        .expect("读取")
        .expect("有记录");
    assert_eq!(record.clock.map(|c| c.source), Some(ClockSource::Manual));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ui_settings_are_saved_and_shared() {
    let fx = Fixture::new().await;
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| s.log.ready).await;

    let overlay = serde_json::json!({ "opacity": 0.85, "locked": true });
    engine
        .set_ui_setting("ui.overlay", overlay.clone())
        .await
        .expect("合法的键");
    assert_eq!(engine.snapshot().ui.get("ui.overlay"), Some(&overlay));
    let err = engine
        .set_ui_setting("overlay", serde_json::json!(1))
        .await
        .expect_err("键必须以 ui. 开头");
    assert!(matches!(err, CommandError::Rejected(_)));
    engine
        .set_ui_setting("ui.temp", serde_json::json!("x"))
        .await
        .expect("合法的键");
    engine
        .set_ui_setting("ui.temp", serde_json::Value::Null)
        .await
        .expect("删除");
    engine.shutdown().await;

    let engine = fx.start();
    let snapshot = wait_for(&engine, "重启", |s| s.log.ready).await;
    assert_eq!(snapshot.ui.get("ui.overlay"), Some(&overlay));
    assert!(!snapshot.ui.contains_key("ui.temp"));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn invalid_reminder_rules_are_rejected_and_nothing_changes() {
    let fx = Fixture::new().await;
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| s.log.ready).await;
    let before = engine.snapshot().reminders.clone();
    let err = engine
        .set_reminders(vec![rule(1, 60, "a"), rule(1, 120, "b")])
        .await
        .expect_err("编号重复");
    assert!(matches!(err, CommandError::Rejected(_)));
    assert_eq!(engine.snapshot().reminders, before);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn batrace_search_works_before_the_first_game_and_preserves_steam64()
-> Result<(), CommandError> {
    let fx = Fixture::new().await;
    let steam = "76561190000000201";
    for query in ["桜 & Dune", "201", steam] {
        Mock::given(method("GET"))
            .and(path("/api/players/search"))
            .and(query_param("q", query))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "players": [{"id": 201, "name": "桜 & Dune", "steam_id": steam, "level": 42}],
                "count": 1
            })))
            .expect(1)
            .mount(&fx.server)
            .await;
    }
    fx.serve_profiles().await;
    let engine = fx.start();
    for query in [" 桜 & Dune ", "201"] {
        let result = engine.search_batrace_players(query).await?;
        assert_eq!(result.count, 1);
        assert_eq!(result.players[0].id, 201);
        assert_eq!(result.players[0].steam_id.as_deref(), Some(steam));
    }
    assert!(
        engine
            .search_batrace_players("  ")
            .await?
            .players
            .is_empty()
    );
    let hit = engine
        .search_batrace_players(steam)
        .await?
        .players
        .remove(0);
    assert!(engine.search_players("", 10).await?.is_empty());
    engine.save_batrace_player(hit.clone()).await?;
    engine.shutdown().await;
    let engine = fx.start();
    let selected = engine
        .player_detail(PlayerId(201))
        .await?
        .expect("已保存打开的玩家");
    assert_eq!(selected.steam_id.as_deref(), Some(steam));
    assert_eq!(selected.name.as_deref(), Some("桜 & Dune"));
    assert_eq!(selected.first_seen_at, None);
    assert_eq!(selected.fetched_at, None);
    engine.refresh_player(PlayerId(201)).await?;
    engine.save_batrace_player(hit).await?;
    let hits = engine.search_players("", 10).await?;
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].id, PlayerId(201));
    assert_eq!(hits[0].name.as_deref(), Some("API-201"));
    assert_eq!(hits[0].encounters, 0);
    engine.shutdown().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn favorites_survive_restart_and_can_be_removed() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "名单就绪", |s| {
        s.log.ready && player(s, 101).is_some()
    })
    .await;
    engine
        .set_player_favorite(PlayerId(101), true)
        .await
        .expect("收藏");
    engine.shutdown().await;

    let engine = fx.start();
    wait_for(&engine, "重新就绪", |s| s.log.ready).await;
    let rows = engine.search_players("", 2).await.expect("默认排序");
    assert!(
        engine
            .player_detail(PlayerId(101))
            .await
            .expect("查询")
            .expect("档案")
            .is_favorite
    );
    assert_eq!(rows[0].id, engine.snapshot().self_id.expect("本机"));
    assert_eq!(rows[1].id, PlayerId(101));
    assert!(rows[1].is_favorite);
    engine
        .set_player_favorite(PlayerId(101), false)
        .await
        .expect("取消收藏");
    let rows = engine.search_players("101", 1).await.expect("按 ID 查询");
    assert!(!rows[0].is_favorite);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn notes_show_up_in_the_match_and_in_the_player_detail() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;

    engine
        .set_note(PlayerId(101), "爱推坦克")
        .await
        .expect("写入备注");
    let snapshot = wait_for(&engine, "快照里有备注", |s| {
        player(s, 101).is_some_and(|p| p.note.as_deref() == Some("爱推坦克"))
    })
    .await;
    assert_eq!(player(&snapshot, 201).and_then(|p| p.note.clone()), None);

    let detail = engine
        .player_detail(PlayerId(101))
        .await
        .expect("查询")
        .expect("有档案");
    assert_eq!(detail.note.map(|n| n.body), Some("爱推坦克".to_owned()));
    assert_eq!(detail.log_name.as_deref(), Some("Ash"));
    assert_eq!(detail.matches.len(), 1);
    assert_eq!(detail.matches[0].relation, Relation::Opponent);
    assert_eq!(detail.encounters.total, 1);
    assert!(!detail.is_self);
    let me = engine
        .player_detail(PlayerId(ME))
        .await
        .expect("查询")
        .expect("有档案");
    assert!(me.is_self);
    assert!(
        engine
            .player_detail(PlayerId(424_242))
            .await
            .expect("查询")
            .is_none()
    );

    let hits = engine.search_players("ash", 10).await.expect("查找");
    assert_eq!(
        hits.iter().map(|h| h.id.get()).collect::<Vec<_>>(),
        vec![101]
    );
    assert!(hits[0].has_note);

    engine.set_note(PlayerId(101), "").await.expect("删除备注");
    wait_for(&engine, "备注已删除", |s| {
        player(s, 101).is_some_and(|p| p.note.is_none())
    })
    .await;
    let err = engine
        .set_note(PlayerId(101), "字".repeat(2001))
        .await
        .expect_err("太长");
    assert!(matches!(err, CommandError::Rejected(_)));
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_single_player_can_be_refreshed_on_demand() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    Mock::given(path("/api/players/201/trace"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!({"traceCount": 4})),
        )
        .up_to_n_times(1)
        .mount(&fx.server)
        .await;
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;

    engine.refresh_player(PlayerId(201)).await.expect("刷新");
    let snapshot = wait_for(&engine, "当前比赛里的资料更新", |s| {
        is_current_profile(s, 201)
    })
    .await;
    assert_eq!(
        player(&snapshot, 201)
            .and_then(|p| p.profile.as_ref())
            .and_then(|p| p.rating),
        Some(1201.0)
    );
    let detail = engine
        .player_detail(PlayerId(201))
        .await
        .expect("查询")
        .expect("有档案");
    assert_eq!(detail.history.len(), 1);
    assert_eq!(detail.trace_count, Some(4));
    assert_eq!(
        player(&snapshot, 201).expect("current player").trace_count,
        Some(4)
    );
    engine
        .refresh_player(PlayerId(201))
        .await
        .expect("trace route unavailable");
    assert_eq!(
        engine
            .player_detail(PlayerId(201))
            .await
            .expect("detail")
            .expect("player")
            .trace_count,
        Some(4)
    );
    assert_eq!(detail.name.as_deref(), Some("API-201"));
    assert_eq!(fx.requests().await, vec![(201, 2)]);
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn importing_history_updates_encounter_counts() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    // 一份更早的日志：与 101 等人同场过一次
    append_to(
        &fx.logs.join("Gamelog__2026_11_15__18_00.log"),
        &finished_match(8_000_001),
    );
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    let snapshot = wait_for(&engine, "补读完成", |s| {
        s.log.ready && s.current.is_some()
    })
    .await;
    assert_eq!(
        player(&snapshot, 101).map(|p| p.encounters.total),
        Some(0),
        "补读只读最新的一份日志"
    );

    let summary = engine.import_history().await.expect("导入");
    assert_eq!((summary.files, summary.matches, summary.failed), (2, 2, 0));
    wait_for(&engine, "同场次数更新", |s| {
        player(s, 101).is_some_and(|p| p.encounters.total == 1)
    })
    .await;

    let again = engine.import_history().await.expect("再导入一次");
    assert_eq!(again.matches, 2);
    assert_eq!(
        player(&engine.snapshot(), 101).map(|p| p.encounters.total),
        Some(1),
        "重复导入不会重复计数"
    );
    engine.shutdown().await;
}

// ---------------------------------------------------------------- 战后归档

const UNITS: &str = include_str!("../../../fixtures/batrace/units.json");

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn match_file_follows_the_selected_id_then_exports_or_downloads_its_report() {
    let fx = Fixture::new().await;
    let id = MatchId(7_000_001);
    let outside = fx.dir.path().join("旧比赛副本.log");
    append_to(&outside, &finished_match(id.get()));
    fx.append(&finished_match(9_000_001));
    let engine = fx.start();
    wait_for(&engine, "已监听另一场比赛", |s| s.log.ready).await;
    engine
        .import_log_files(vec![outside.clone()])
        .await
        .expect("导入");
    engine.shutdown().await;

    let engine = fx.start();
    wait_for(&engine, "重启完成", |s| s.log.ready).await;
    assert_eq!(
        engine.match_file(id).await.expect("定位导入的日志").path(),
        outside
    );
    let legacy = fx.logs.join("Gamelog__2026_11_14__10_00.log");
    append_to(&legacy, &finished_match(6_000_001));
    assert_eq!(
        engine
            .match_file(MatchId(6_000_001))
            .await
            .expect("定位无来源路径的旧记录")
            .path(),
        legacy
    );

    // 同一路径被复用，里面只有编号前缀相同的另一场比赛。
    std::fs::write(&outside, finished_match(70_000_010)).expect("替换副本");
    let report = include_str!("../../../fixtures/batrace/match_report.json");
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .and(query_param("matchid", id.to_string()))
        .respond_with(json(report))
        .expect(1)
        .mount(&fx.server)
        .await;
    // 玩家档案必须导出 JSON，即使本场也有可定位的日志。
    std::fs::write(&outside, finished_match(id.get())).expect("恢复测试日志");
    let file = engine.report_file(id).await.expect("下载玩家战报");
    let expected = fx.dir.path().join("match-reports/fight_7000001.json");
    assert_eq!(file, expected);
    assert_eq!(
        engine.match_file(id).await.expect("定位日志").path(),
        outside
    );
    std::fs::write(&outside, finished_match(70_000_010)).expect("替换测试副本");
    assert_eq!(
        std::fs::read_to_string(&expected).expect("完整 JSON"),
        report
    );
    engine.shutdown().await;

    std::fs::remove_file(&expected).expect("删除导出的测试副本");
    let engine = fx.start();
    assert_eq!(
        engine
            .match_file(id)
            .await
            .expect("从数据库离线导出")
            .path(),
        expected
    );
    let missing = MatchId(6_000_002);
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .and(query_param("matchid", missing.to_string()))
        .respond_with(ResponseTemplate::new(404))
        .mount(&fx.server)
        .await;
    assert!(engine.match_file(missing).await.is_err());
    assert!(!expected.with_file_name("fight_6000002.json").exists());
    engine.shutdown().await;
}

fn json(body: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_raw(body.to_owned(), "application/json")
}

/// 战报请求了几次。
async fn report_requests(fx: &Fixture) -> usize {
    fx.server
        .received_requests()
        .await
        .unwrap_or_default()
        .iter()
        .filter(|r| r.url.path() == "/api/match")
        .count()
}

fn quick_reports(mut config: EngineConfig) -> EngineConfig {
    config.report_schedule = vec![
        Duration::from_secs(1),
        Duration::from_secs(2),
        Duration::from_secs(60),
    ];
    config.report_schedule_unplayed = vec![Duration::from_secs(1)];
    config.report_poll_interval = Duration::from_millis(30);
    config.report_spacing = Duration::from_millis(5);
    config
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_finished_match_is_archived_once_the_report_appears() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    // 第一次还没收录，第二次有了
    let mut ranked: serde_json::Value =
        serde_json::from_str(include_str!("../../../fixtures/batrace/match_report.json"))
            .expect("战报样本");
    ranked["matchInfo"]["Data"]
        .as_object_mut()
        .expect("样本玩家名单")
        .remove("100900");
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .and(query_param("matchid", "9000001"))
        .respond_with(ResponseTemplate::new(404))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&fx.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .and(query_param("matchid", "9000001"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ranked))
        .mount(&fx.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/units"))
        .respond_with(json(UNITS))
        .mount(&fx.server)
        .await;

    let engine = fx.start_with(quick_reports(fx.config()));
    fx.append(&finished_match(9_000_001));
    wait_for(&engine, "比赛结束", |s| {
        s.current.as_ref().is_some_and(|m| m.phase == Phase::Ended)
    })
    .await;
    wait_for(&engine, "排队等战报", |s| s.archive.pending == 1).await;
    assert_eq!(report_requests(&fx).await, 0, "没到时间不请求");

    // 结束后 1 秒：第一次尝试，还没有
    fx.clock.set(ts("19:06:21.200"));
    let mut tries = 0;
    while report_requests(&fx).await == 0 {
        tries += 1;
        assert!(tries < 200, "应该已经试过一次");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let history = engine.match_history(10, 0).await.expect("比赛记录");
    assert!(
        matches!(history[0].report, ReportState::Pending { attempts: 1, .. }),
        "{:?}",
        history[0].report
    );
    assert!(
        engine
            .match_report(MatchId(9_000_001))
            .await
            .expect("读")
            .is_none()
    );

    // 结束后 2 秒：第二次，取到了
    fx.clock.set(ts("19:06:22.200"));
    let snapshot = wait_for(&engine, "战报归档", |s| {
        s.archive.last_archived == Some(MatchId(9_000_001))
    })
    .await;
    assert_eq!(snapshot.archive.pending, 0);
    assert_eq!(report_requests(&fx).await, 2);

    let history = engine.match_history(10, 0).await.expect("比赛记录");
    assert_eq!(history[0].match_id, MatchId(9_000_001));
    assert!(matches!(history[0].report, ReportState::Ready { .. }));

    // 有了战报之后取单位目录
    let mut view = None;
    for _ in 0..200 {
        let v = engine
            .match_report(MatchId(9_000_001))
            .await
            .expect("读")
            .expect("有战报");
        if v.catalog_fetched_at.is_some() {
            view = Some(v);
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let view = view.expect("单位目录应该已经取到");
    assert_eq!(view.map.as_deref(), Some("Airport"));
    assert_eq!(view.self_id, Some(PlayerId(ME)));
    let analysis = view.analysis.expect("多人战报");
    assert!(!analysis.players.is_empty());
    let archived = engine
        .player_fights(analysis.players[0].id)
        .await
        .expect("玩家归档");
    assert!(
        archived
            .fights
            .iter()
            .any(|f| f.match_id == MatchId(9_000_001) && f.has_local_log && f.played_together)
    );

    // 已经有战报：手动请求什么也不做
    engine
        .fetch_report(MatchId(9_000_001))
        .await
        .expect("手动请求");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(report_requests(&fx).await, 2);
    engine.shutdown().await;

    // 战报的开始时间修正了计时基准
    let store = Store::open(&fx.store_path()).expect("长期库");
    let record = store
        .match_record(MatchId(9_000_001))
        .expect("读")
        .expect("有比赛");
    assert_eq!(record.clock.map(|c| c.source), Some(ClockSource::Report));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_report_that_never_appears_is_given_up_and_can_be_requested_again() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&fx.server)
        .await;

    // 应用关着的时候比赛就结束了，而且已经过了全部时间点：启动后只试一次
    fx.append(&finished_match(9_000_002));
    fx.clock.set(ts("19:30:00.000"));
    let engine = fx.start_with(quick_reports(fx.config()));
    let mut tries = 0;
    loop {
        let history = engine.match_history(10, 0).await.expect("比赛记录");
        if history
            .first()
            .is_some_and(|r| matches!(r.report, ReportState::GaveUp { .. }))
        {
            break;
        }
        tries += 1;
        assert!(tries < 200, "应该已经放弃：{history:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(report_requests(&fx).await, 1);

    // 手动再试：马上请求一次
    engine
        .fetch_report(MatchId(9_000_002))
        .await
        .expect("手动请求");
    let mut tries = 0;
    while report_requests(&fx).await < 2 {
        tries += 1;
        assert!(tries < 200, "手动请求应该马上发出");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    engine.shutdown().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_match_cancelled_at_deployment_never_requests_a_report() {
    let fx = Fixture::new().await;
    fx.serve_profiles().await;
    Mock::given(method("GET"))
        .and(path("/api/match"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&fx.server)
        .await;

    // 准备阶段一结束比赛就结束了（计时起点是场景加载后 60 秒）
    let id = 9_000_003;
    fx.append(
        &(waiting_room(id, "18:52:05.318")
            + &game_room(id, "18:53:01.979", &ROSTER)
            + &scenario_loaded("18:53:33.861")
            + &match_ended(id, "18:54:33.910")),
    );
    fx.clock.set(ts("18:54:34.000"));
    let engine = fx.start_with(quick_reports(fx.config()));
    wait_for(&engine, "识别结束", |s| {
        s.current.as_ref().is_some_and(|m| m.phase == Phase::Ended)
    })
    .await;
    let history = engine.match_history(10, 0).await.expect("比赛记录");
    assert_eq!(history[0].report, ReportState::Cancelled);
    engine
        .fetch_report(MatchId(id))
        .await
        .expect("拦截手动请求");
    assert!(
        engine
            .match_report(MatchId(id))
            .await
            .expect("读取")
            .is_none()
    );
    fx.clock.set(ts("19:54:35.000"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(report_requests(&fx).await, 0);
    assert_eq!(engine.snapshot().archive.pending, 0);
    engine.shutdown().await;
}

#[tokio::test]
async fn stb_player_history_archives_once_and_keeps_partial_results_after_restart() {
    let fx = Fixture::new().await;
    let stb = MockServer::start().await;
    Mock::given(path("/user/101/last_fights"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(serde_json::json!(["99", "99", "98"])),
        )
        .mount(&stb)
        .await;
    Mock::given(path("/fights/fight_99.json")).respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({"Data":{"101":{"Id":101,"TeamId":1,"OldRating":1800,"NewRating":1821,"UnitData":{"a":{"Id":195},"b":{"Id":123}}},"102":{"Id":102},"103":{"Id":103,"TeamId":100}},"WinnerTeam":1,"MapId":22,"TotalPlayTimeInSec":300,"StartTime":1000}))).expect(1).mount(&stb).await;
    Mock::given(path("/fights/fight_98.json"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&stb)
        .await;
    let mut config = fx.config();
    config.api.upstream = Some(bax_batrace::client::UpstreamConfig {
        api_url: stb.uri(),
        reports_url: stb.uri(),
    });
    let id = PlayerId(101);
    let engine = fx.start_with(config.clone());
    assert!(
        engine
            .sync_player_fights(id, 20)
            .await
            .expect("sync")
            .contains("本次收录 1 场")
    );
    engine.shutdown().await;
    let engine = fx.start_with(config);
    let archive = engine.player_fights(id).await.expect("persisted list");
    assert_eq!(
        archive.last_queried_at,
        Some(bax_engine::Clock::now(&fx.clock))
    );
    let rows = archive.fights;
    assert_eq!(rows.len(), 1);
    assert!(!rows[0].has_local_log);
    assert!(!rows[0].played_together);
    assert_eq!(rows[0].won, Some(true));
    assert_eq!(rows[0].mode, bax_engine::MatchMode::Custom);
    assert!(
        rows[0].specs.is_empty() && rows[0].composition.is_empty() && rows[0].opening.is_none()
    );
    let losing = engine
        .player_fights(PlayerId(102))
        .await
        .expect("other side");
    assert_eq!(losing.last_queried_at, None);
    assert!(!losing.has_synced_fights);
    assert_eq!(losing.fights[0].won, Some(false));
    let spectators = engine
        .player_fights(PlayerId(103))
        .await
        .expect("spectator");
    assert_eq!(spectators.fights[0].won, None);
    assert_eq!(spectators.fights[0].team, Some(Team::Spectators));
    let store = Store::open(&fx.store_path()).expect("归档");
    for (self_id, together) in [(PlayerId(102), true), (id, false), (PlayerId(999), false)] {
        let fights = store
            .player_fights(id, Some(self_id))
            .expect("读取同场标识");
        assert_eq!(fights[0].played_together, together);
    }
    assert!(rows[0].performance.is_none());
    assert_eq!(rows[0].rating_delta, None);
    assert_eq!(rows[0].map.as_deref(), Some("伊格纳利纳核电站"));
    assert_eq!(rows[0].match_id, MatchId(99));
    assert_eq!(rows[0].start, Some(Timestamp::from_secs(1000)));
    assert!(
        engine
            .match_report(MatchId(99))
            .await
            .expect("analysis")
            .is_some()
    );
    assert!(
        engine
            .sync_player_fights(id, 20)
            .await
            .expect("repeat")
            .contains("已有 1 场")
    );
    assert!(
        fx.server
            .received_requests()
            .await
            .expect("requests")
            .iter()
            .all(|r| r.url.path() == "/api/units")
    );
    engine.shutdown().await;
}

#[tokio::test]
async fn archive_search_can_stop_an_inflight_report_and_restart_with_a_limit() {
    let fx = Fixture::new().await;
    let stb = MockServer::start().await;
    let id = PlayerId(101);
    for (route, body, delay, calls) in [
        (
            "/user/101/last_fights",
            serde_json::json!(["40", "39", "38"]),
            0,
            1,
        ),
        (
            "/fights/fight_40.json",
            serde_json::json!({"Data":{"101":{"Id":101}}}),
            0,
            1,
        ),
        (
            "/fights/fight_39.json",
            serde_json::json!({"Data":{"101":{"Id":101}}}),
            15,
            1,
        ),
        ("/fights/fight_38.json", serde_json::json!({}), 0, 0),
    ] {
        Mock::given(path(route))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(body)
                    .set_delay(Duration::from_secs(delay)),
            )
            .expect(calls)
            .mount(&stb)
            .await;
    }
    let mut cfg = fx.config();
    cfg.api.upstream = Some(bax_batrace::client::UpstreamConfig {
        api_url: stb.uri(),
        reports_url: stb.uri(),
    });
    let engine = fx.start_with(cfg);
    assert!(engine.sync_player_fights(id, 0).await.is_err());
    assert!(engine.sync_player_fights(id, 101).await.is_err());
    assert!(
        engine
            .player_fights(id)
            .await
            .expect("读取未查询的归档")
            .last_queried_at
            .is_none()
    );
    let stop = async {
        loop {
            if stb
                .received_requests()
                .await
                .expect("request log")
                .iter()
                .any(|r| r.url.path() == "/fights/fight_39.json")
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(engine.sync_player_fights(id, 1).await.is_err());
        engine.stop_player_fights(id);
    };
    let (status, ()) = tokio::time::timeout(Duration::from_secs(5), async {
        tokio::join!(engine.sync_player_fights(id, 3), stop)
    })
    .await
    .expect("stop cancels the in-flight HTTP wait");
    assert!(status.expect("stopped").contains("已停止"));
    let partial = engine.player_fights(id).await.expect("partial archive");
    assert_eq!(partial.fights.len(), 1);
    assert!(partial.last_queried_at.is_some());
    assert!(partial.has_synced_fights);
    assert!(
        engine
            .sync_player_fights(id, 1)
            .await
            .expect("restart")
            .contains("已有 1 场")
    );
    engine.shutdown().await;
}
