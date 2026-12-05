//! 名单出来后，为名单上的每名玩家取一次比赛摘要，让开局前的实力评级有足够的场次。
//!
//! 每名玩家通常一次请求（BATrace `/api/players/matches`），本地与第一页合计不足 20 场有效排位时再取一页。
//! 本地战报已经够多的玩家、不久前取过摘要的玩家不再取。
//! 摘要只进实力评级的内存缓存；取到后借归档事件让界面重读评级。
use crate::reports::ReportEvent;
use crate::strength::{self, Cache, WANTED_MATCHES};
use crate::{Clock, Snapshot};
use bax_batrace::{ApiError, BatraceClient};
use bax_core::{MatchId, PlayerId, Team, Timestamp};
use bax_store::Store;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// 摘要取回后这么久之内不重取：连续几局遇到同一批人时不必再问。
const FRESH_MILLIS: i64 = 30 * 60 * 1000;
/// 连续非限流临时错误达到这次数后本场停止。
const MAX_CONSECUTIVE_ERRORS: u8 = 3;
/// 两次请求之间的最小间隔。
const REQUEST_INTERVAL: Duration = Duration::from_millis(450);

/// 显示当前名单的页面。任一页面的评级选的是「实力评级」才取摘要。
const ROSTER_PAGES: [&str; 2] = ["match", "overlay"];

/// 设置 → 玩家信息显示里，当前对局或悬浮窗选了「实力评级」。
fn wanted(snapshot: &Snapshot) -> bool {
    if let Some(display) = snapshot
        .ui
        .get("ui.playerDisplay")
        .filter(|v| v.is_object())
    {
        let global = display["rating"].as_str() == Some("strength");
        return ROSTER_PAGES.iter().any(|&page| {
            if page == "overlay" && display["overlay"].as_str() != Some("custom") {
                return global;
            }
            match display["pages"][page]["rating"].as_str() {
                Some("strength") => true,
                Some("off" | "maggot") => false,
                _ => global,
            }
        });
    }
    ROSTER_PAGES.iter().any(|page| {
        snapshot
            .ui
            .get(&format!("ui.playerDisplay.{page}.ratingMode"))
            .and_then(|mode| mode.as_str())
            == Some("strength")
    })
}

/// 名单上要取摘要的玩家：先对手，再队友，最后本机。身份与资料查询走完之后才开始。
fn targets(snapshot: &Snapshot) -> Vec<PlayerId> {
    if !wanted(snapshot) {
        return vec![];
    }
    let Some(m) = &snapshot.current else {
        return vec![];
    };
    let Some(self_team @ (Team::Alpha | Team::Bravo)) = m.self_team else {
        return vec![];
    };
    if !m.roster_known
        || snapshot.api.in_flight + snapshot.api.queued > 0
        || snapshot.api.paused_until.is_some()
    {
        return vec![];
    }
    let mut players: Vec<_> = m
        .players
        .iter()
        .filter(|p| matches!(p.team, Some(Team::Alpha | Team::Bravo)))
        .collect();
    players.sort_by_key(|p| {
        if p.is_self {
            2
        } else if p.team == Some(self_team) {
            1
        } else {
            0
        }
    });
    players.into_iter().map(|p| p.id).collect()
}

fn fresh_feed(cache: &Cache, player: PlayerId, now: Timestamp) -> bool {
    cache
        .feed_fetched_at(player)
        .is_some_and(|at| now.millis_since(at) < FRESH_MILLIS)
}

#[derive(Default)]
struct Budget {
    match_key: Option<(MatchId, Timestamp)>,
    attempted: HashSet<PlayerId>,
    consecutive_errors: u8,
    stopped: bool,
}

impl Budget {
    fn select(&mut self, key: (MatchId, Timestamp)) {
        if self.match_key != Some(key) {
            *self = Self {
                match_key: Some(key),
                ..Self::default()
            };
        }
    }

    /// 每名玩家每场只问一次；不需要取的玩家记下来，之后不再检查。
    fn take(&mut self, player: PlayerId, settled: impl FnOnce() -> bool) -> bool {
        if self.stopped || self.attempted.contains(&player) {
            return false;
        }
        self.attempted.insert(player);
        !settled()
    }

    fn note_success(&mut self) {
        self.consecutive_errors = 0;
    }

    fn note_error(&mut self, err: &ApiError) -> bool {
        match err {
            ApiError::RateLimited { .. } | ApiError::Rejected { .. } | ApiError::Challenge => {
                self.stopped = true;
            }
            ApiError::NotFound | ApiError::Decode(_) => {}
            _ => {
                self.consecutive_errors = self.consecutive_errors.saturating_add(1);
                if self.consecutive_errors >= MAX_CONSECUTIVE_ERRORS {
                    self.stopped = true;
                }
            }
        }
        self.stopped
    }
}

pub(crate) async fn run(
    mut store: Store,
    client: BatraceClient,
    clock: Arc<dyn Clock>,
    cache: Arc<Cache>,
    mut snapshots: watch::Receiver<Arc<Snapshot>>,
    events: mpsc::UnboundedSender<ReportEvent>,
) {
    let mut budget = Budget::default();
    let mut interval = tokio::time::interval(REQUEST_INTERVAL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = interval.tick() => {},
            result = snapshots.changed() => { if result.is_err() { break; } continue; }
        }
        let snapshot = snapshots.borrow().clone();
        let Some(key) = crate::spec_worker::identity(&snapshot) else {
            continue;
        };
        budget.select(key);
        let now = clock.now();
        let target = targets(&snapshot)
            .into_iter()
            .find(|player| budget.take(*player, || fresh_feed(&cache, *player, now)));
        let Some(player) = target else {
            continue;
        };
        // 首次核对有效性可能要解析多份完整战报，放到阻塞线程池。
        let read_cache = Arc::clone(&cache);
        let Ok((connection, local_ids)) = tokio::task::spawn_blocking(move || {
            let ids = strength::local_sample_ids(&store, &read_cache, player);
            (store, ids)
        })
        .await
        else {
            break;
        };
        store = connection;
        let local_ids = match local_ids {
            Ok(ids) if ids.len() < WANTED_MATCHES => ids,
            Ok(_) => continue,
            Err(err) => {
                tracing::warn!(player = %player, error = %err, "读取评级样本失败");
                continue;
            }
        };
        let current = snapshots.borrow().clone();
        if crate::spec_worker::identity(&current) != Some(key)
            || !targets(&current).contains(&player)
        {
            budget.attempted.remove(&player);
            continue;
        }
        let request = strength::fetch_feed(&client, player, &local_ids);
        tokio::pin!(request);
        let response = loop {
            tokio::select! {
                result = &mut request => break Some(result),
                changed = snapshots.changed() => {
                    if changed.is_err() { return; }
                    let current = snapshots.borrow();
                    if crate::spec_worker::identity(&current) != Some(key) || !wanted(&current) { break None; }
                }
            }
        };
        match response {
            Some(Ok((feed, later_error))) => {
                match &later_error {
                    Some(err) => {
                        if budget.note_error(err) {
                            tracing::info!(kind = ?err.kind(), "比赛摘要补取停止，本场不重试");
                        }
                    }
                    None => budget.note_success(),
                }
                let valid = feed.len();
                cache.set_feed(player, feed, clock.now());
                // 没有新战报入库，只是评级的依据变了：让界面重读一次。
                let pending = store.pending_reports().unwrap_or(0);
                let _ = events.send(ReportEvent {
                    pending,
                    archived: None,
                });
                tracing::debug!(player = %player, valid, "比赛摘要已取回，用于实力评级");
            }
            Some(Err(err)) => {
                if budget.note_error(&err) {
                    tracing::info!(kind = ?err.kind(), "比赛摘要补取停止，本场不重试");
                } else {
                    tracing::debug!(player = %player, kind = ?err.kind(), "这名玩家的比赛摘要没有取到");
                }
            }
            None => {}
        }
        interval.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FetchState, MatchView, PlayerView};
    use bax_core::{Connection, Phase};

    /// 本机 900101 在 Alpha，900102 是队友，900103–900105 是对手，900106 旁观。
    fn snapshot() -> Snapshot {
        let mut s = Snapshot::initial();
        s.log.ready = true;
        s.ui.insert(
            "ui.playerDisplay.overlay.ratingMode".into(),
            serde_json::json!("strength"),
        );
        let players = (900_101..=900_106)
            .map(|id| PlayerView {
                trace_count: None,
                id: PlayerId(id),
                name: None,
                log_name: None,
                team: Some(match id {
                    900_101 | 900_102 => Team::Alpha,
                    900_106 => Team::Spectators,
                    _ => Team::Bravo,
                }),
                is_self: id == 900_101,
                profile: None,
                profile_fetched_at: None,
                profile_current: true,
                fetch: FetchState::Idle,
                encounters: Default::default(),
                note: None,
            })
            .collect();
        s.current = Some(MatchView {
            labels: Default::default(),
            mode: crate::MatchMode::Unknown,
            match_id: MatchId(900_001),
            phase: Phase::Deployment,
            connection: Connection::Connected,
            rejoined: false,
            map: None,
            scenario: None,
            deck: None,
            clock: None,
            discovered_at: Timestamp::from_millis(1),
            ended_at: None,
            self_team: Some(Team::Alpha),
            roster_known: true,
            connecting_names: vec![],
            pending_names: Default::default(),
            inferred_parties: Vec::new(),
            inferred_teammates: Vec::new(),
            players,
            teams: vec![],
        });
        s
    }

    #[test]
    fn summary_requests_wait_for_the_official_roster_and_team_assignments() {
        let mut s = snapshot();
        s.current.as_mut().expect("对局").roster_known = false;
        assert!(targets(&s).is_empty());
        let m = s.current.as_mut().expect("对局");
        m.roster_known = true;
        m.self_team = None;
        assert!(targets(&s).is_empty());
        let m = s.current.as_mut().expect("对局");
        m.self_team = Some(Team::Alpha);
        m.players
            .iter_mut()
            .find(|p| p.id == PlayerId(900_103))
            .expect("玩家")
            .team = None;
        assert_eq!(
            targets(&s),
            [900_104, 900_105, 900_102, 900_101].map(PlayerId)
        );
    }

    #[test]
    fn opponents_come_first_and_spectators_are_left_out() {
        let mut s = snapshot();
        let ids: Vec<u64> = targets(&s).into_iter().map(|id| id.get()).collect();
        assert_eq!(ids, [900_103, 900_104, 900_105, 900_102, 900_101]);
        // 资料还在查询时先不动。
        s.api.queued = 1;
        assert!(targets(&s).is_empty());
    }

    #[test]
    fn nothing_is_fetched_unless_a_roster_page_shows_the_strength_rating() {
        let mut s = snapshot();
        for (key, mode) in [
            ("ui.playerDisplay.overlay.ratingMode", "maggot"),
            ("ui.playerDisplay.profile.ratingMode", "strength"),
        ] {
            s.ui.insert(key.into(), serde_json::json!(mode));
        }
        assert!(targets(&s).is_empty());
        s.ui.insert(
            "ui.playerDisplay.match.ratingMode".into(),
            serde_json::json!("strength"),
        );
        assert_eq!(targets(&s).len(), 5);
    }

    #[test]
    fn roster_uses_global_rating_and_only_active_page_overrides() {
        use serde_json::json;
        let mut s = snapshot(); // 旧格式曾启用悬浮窗评级。
        for (display, expected) in [
            (json!({ "rating": "off" }), false),
            (json!({ "rating": "strength" }), true),
            (
                json!({ "rating": "off", "pages": { "match": { "rating": "strength" } } }),
                true,
            ),
            (
                json!({ "overlay": "compact", "pages": { "overlay": { "rating": "strength" } } }),
                false,
            ),
            (
                json!({ "overlay": "custom", "pages": { "overlay": { "rating": "strength" } } }),
                true,
            ),
            (
                json!({ "rating": "strength", "overlay": "custom", "pages": { "match": { "rating": "maggot" }, "overlay": { "rating": "off" } } }),
                false,
            ),
        ] {
            s.ui.insert("ui.playerDisplay".into(), display.clone());
            assert_eq!(wanted(&s), expected, "{display}");
        }
    }

    #[test]
    fn each_player_is_asked_once_per_match_and_settled_players_are_skipped() {
        let mut budget = Budget::default();
        let key = (MatchId(900_001), Timestamp::from_millis(1));
        budget.select(key);
        assert!(budget.take(PlayerId(900_103), || false));
        assert!(!budget.take(PlayerId(900_103), || false));
        assert!(!budget.take(PlayerId(900_104), || true));
        // 已经判定不需要取的玩家不再检查。
        assert!(!budget.take(PlayerId(900_104), || panic!("不应再检查")));
        budget.select(key);
        assert!(!budget.take(PlayerId(900_103), || false));
        budget.select((MatchId(900_002), Timestamp::from_millis(2)));
        assert!(budget.take(PlayerId(900_103), || false));
        budget.stopped = true;
        assert!(!budget.take(PlayerId(900_105), || false));
    }

    #[test]
    fn only_recent_feeds_are_fresh() {
        let cache = Cache::default();
        let player = PlayerId(900_103);
        let now = Timestamp::from_millis(FRESH_MILLIS * 3);
        assert!(!fresh_feed(&cache, player, now));
        cache.set_feed(player, vec![], now.plus_millis(-FRESH_MILLIS - 1));
        assert!(!fresh_feed(&cache, player, now));
        cache.set_feed(player, vec![], now.plus_millis(-1000));
        assert!(fresh_feed(&cache, player, now));
    }

    #[tokio::test]
    async fn every_listed_player_gets_one_request_and_the_interface_is_told() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/players/matches"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(serde_json::json!({ "matches": [], "totalCount": 0 })),
            )
            .expect(5)
            .mount(&server)
            .await;
        let client = BatraceClient::new(bax_batrace::ClientConfig {
            upstream: None,
            base_url: server.uri(),
            ..Default::default()
        })
        .expect("client");
        let cache = Arc::new(Cache::default());
        let mut early = snapshot();
        early.current.as_mut().expect("对局").roster_known = false;
        let (tx, rx) = watch::channel(Arc::new(early));
        let (events, mut observed) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(
            Store::open_in_memory().expect("store"),
            client,
            Arc::new(crate::ManualClock::new(Timestamp::from_millis(1))),
            Arc::clone(&cache),
            rx,
            events,
        ));
        tokio::time::sleep(REQUEST_INTERVAL * 2).await;
        assert!(
            server
                .received_requests()
                .await
                .expect("请求记录")
                .is_empty()
        );
        tx.send(Arc::new(snapshot())).expect("正式名单");
        for _ in 0..5 {
            let event = tokio::time::timeout(Duration::from_secs(5), observed.recv())
                .await
                .expect("event")
                .expect("open");
            assert!(event.archived.is_none());
        }
        // 五个人都问过了，不再发请求。
        tokio::time::sleep(Duration::from_millis(1200)).await;
        assert!(cache.feed_fetched_at(PlayerId(900_103)).is_some());
        assert!(cache.feed_fetched_at(PlayerId(900_106)).is_none());
        drop(tx);
        task.await.expect("worker");
        server.verify().await;
    }
}
