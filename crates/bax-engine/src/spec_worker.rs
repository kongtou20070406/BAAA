//! 身份查询完成后，按轮询深度补取敌方最近多场战报，用于更精准地识别战前阵营专精与敌方空军挂载。
use crate::reports::ReportEvent;
use crate::{Clock, Snapshot};
use bax_batrace::{ApiError, BatraceClient};
use bax_core::{Connection, MatchId, Phase, PlayerId, Team, Timestamp};
use bax_store::Store;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{mpsc, watch};

/// 每名敌方玩家最多向前追溯的最近场次数。
const MATCHES_PER_ENEMY: usize = 6;
/// 单场对局内最多发起的战报补取请求数。
const MAX_REQUESTS: u8 = 25;
/// 连续非限流临时错误达到这次数后本场停止。
const MAX_CONSECUTIVE_ERRORS: u8 = 3;
/// 两次补取之间的最小间隔。
const REQUEST_INTERVAL: Duration = Duration::from_millis(450);

/// 可以为它补取数据的当前比赛：日志就绪、未结束、不是 PvE 或自定义、连接正常。
pub(crate) fn identity(snapshot: &Snapshot) -> Option<(MatchId, Timestamp)> {
    let m = snapshot.current.as_ref()?;
    (snapshot.log.ready
        && m.phase != Phase::Ended
        && !matches!(m.mode, crate::MatchMode::Pve | crate::MatchMode::Custom)
        && m.connection == Connection::Connected)
        .then_some((m.match_id, m.discovered_at))
}

fn targets(snapshot: &Snapshot) -> Vec<(PlayerId, MatchId)> {
    let Some(m) = &snapshot.current else {
        return vec![];
    };
    if snapshot.api.in_flight + snapshot.api.queued > 0 || snapshot.api.paused_until.is_some() {
        return vec![];
    }
    if !m.roster_known {
        return vec![];
    }
    let Some(team @ (Team::Alpha | Team::Bravo)) = m.self_team else {
        return vec![];
    };
    let enemies: Vec<(PlayerId, &[MatchId])> = m
        .players
        .iter()
        .filter(|p| {
            matches!(p.team, Some(Team::Alpha | Team::Bravo)) && p.team != Some(team) && !p.is_self
        })
        .filter_map(|p| Some((p.id, p.profile.as_ref()?.recent_matches.as_slice())))
        .collect();
    // 广度优先轮询：先补齐所有对手的最近 1 场，再补第 2、3… 场，开局立刻见效。
    let mut out = Vec::new();
    for depth in 0..MATCHES_PER_ENEMY {
        for &(player, matches) in &enemies {
            if let Some(&match_id) = matches.get(depth)
                && match_id != m.match_id
            {
                out.push((player, match_id));
            }
        }
    }
    out
}

#[derive(Default)]
struct Budget {
    match_key: Option<(MatchId, Timestamp)>,
    attempted: HashSet<MatchId>,
    requests: u8,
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
    fn take(&mut self, id: MatchId, cached: bool) -> bool {
        if self.stopped || self.attempted.contains(&id) {
            return false;
        }
        if cached {
            self.attempted.insert(id);
            return false;
        }
        if self.requests >= MAX_REQUESTS {
            return false;
        }
        self.attempted.insert(id);
        self.requests += 1;
        true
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
        let Some(key) = identity(&snapshot) else {
            continue;
        };
        budget.select(key);
        let target = targets(&snapshot)
            .into_iter()
            .find(|(_, id)| budget.take(*id, store.has_report(*id).unwrap_or(false)));
        let Some((player, match_id)) = target else {
            continue;
        };
        let request = client.match_report(match_id);
        tokio::pin!(request);
        let response = loop {
            tokio::select! {
                result = &mut request => break Some(result),
                changed = snapshots.changed() => {
                    if changed.is_err() || identity(&snapshots.borrow()) != Some(key) { break None; }
                }
            }
        };
        match response {
            Some(Ok(fetched)) => {
                budget.note_success();
                if fetched.data.players().any(|(id, _)| id == player)
                    && let Ok(players) = store.save_report_with_players(
                        match_id,
                        &fetched.raw,
                        crate::postmatch::report_meta(&fetched.data),
                        clock.now(),
                    )
                {
                    let pending = store.pending_reports().unwrap_or(0);
                    let _ = events.send(ReportEvent {
                        pending,
                        archived: Some((match_id, players)),
                    });
                }
                tracing::debug!(player = %player, match_id = %match_id, requests = budget.requests, "敌方历史战报已补取");
            }
            Some(Err(err)) => {
                if budget.note_error(&err) {
                    tracing::info!(requests = budget.requests, kind = ?err.kind(), "敌方战报补取停止，本场不重试");
                } else {
                    tracing::debug!(match_id = %match_id, kind = ?err.kind(), "跳过单场异常战报，继续补取");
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
    use crate::{FetchState, MatchView, PlayerView, ProfileSummary};

    fn snapshot() -> Snapshot {
        let mut s = Snapshot::initial();
        s.log.ready = true;
        let players = (101..=106)
            .map(|id| PlayerView {
                trace_count: None,
                id: PlayerId(id),
                name: None,
                log_name: None,
                team: Some(if id == 101 { Team::Alpha } else { Team::Bravo }),
                is_self: id == 101,
                profile: ProfileSummary::from_json(&format!(
                    r#"{{"info":{{"id":{id}}},"last_fights_data":["{}"]}}"#,
                    900100 + id
                )),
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
            match_id: MatchId(900001),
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
    fn only_resolved_enemies_after_identity_requests_are_selected() {
        let mut s = snapshot();
        assert_eq!(targets(&s).len(), 5);
        assert!(targets(&s).iter().all(|(id, _)| *id != PlayerId(101)));
        s.api.in_flight = 1;
        assert!(targets(&s).is_empty());
        s.api.in_flight = 0;
        s.current.as_mut().expect("match").self_team = None;
        assert!(targets(&s).is_empty());
        let mut s = snapshot();
        s.current.as_mut().expect("match").phase = Phase::Ended;
        assert!(identity(&s).is_none());
        let mut s = snapshot();
        s.current.as_mut().expect("match").roster_known = false;
        assert!(targets(&s).is_empty());
    }

    #[tokio::test]
    async fn throttling_stops_extra_requests_without_retries() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/match"))
            .respond_with(ResponseTemplate::new(429))
            .expect(1)
            .mount(&server)
            .await;
        let client = BatraceClient::new(bax_batrace::ClientConfig {
            upstream: None,
            base_url: server.uri(),
            ..Default::default()
        })
        .expect("client");
        let (tx, rx) = watch::channel(Arc::new(snapshot()));
        let (events, _) = mpsc::unbounded_channel();
        let task = tokio::spawn(run(
            Store::open_in_memory().expect("store"),
            client,
            Arc::new(crate::ManualClock::new(Timestamp::from_millis(1))),
            rx,
            events,
        ));
        tokio::time::sleep(Duration::from_millis(2200)).await;
        drop(tx);
        task.await.expect("worker");
        server.verify().await;
    }

    #[tokio::test]
    async fn shared_latest_match_is_fetched_once_from_stb_and_archived() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/fights/fight_900100.json"))
            .respond_with(ResponseTemplate::new(200).set_body_json(serde_json::json!({
                "StartTime":1000,"Data":{"102":{"Id":102}}
            })))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(path("/api/match"))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&server)
            .await;
        let mut config = bax_batrace::ClientConfig {
            base_url: server.uri(),
            ..Default::default()
        };
        let upstream = config.upstream.as_mut().expect("STB enabled by default");
        upstream.reports_url = server.uri();
        upstream.api_url = server.uri();
        let client = BatraceClient::new(config).expect("client");
        let mut s = snapshot();
        for p in &mut s.current.as_mut().expect("match").players {
            p.profile.as_mut().expect("profile").recent_matches = vec![MatchId(900100)];
        }
        let (tx, rx) = watch::channel(Arc::new(s));
        let (events, mut observed) = mpsc::unbounded_channel();
        let dir = tempfile::tempdir().expect("dir");
        let db = dir.path().join("store.db");
        let task = tokio::spawn(run(
            Store::open(&db).expect("store"),
            client,
            Arc::new(crate::ManualClock::new(Timestamp::from_millis(1))),
            rx,
            events,
        ));
        let event = tokio::time::timeout(Duration::from_secs(3), observed.recv())
            .await
            .expect("event")
            .expect("archived");
        assert_eq!(event.archived.map(|(id, _)| id), Some(MatchId(900100)));
        assert!(
            Store::open(&db)
                .expect("reader")
                .has_report(MatchId(900100))
                .expect("cached")
        );
        tokio::time::sleep(Duration::from_millis(1200)).await;
        drop(tx);
        task.await.expect("worker");
        server.verify().await;
    }
    #[test]
    fn budget_deduplicates_caches_caps_and_survives_roster_transition() {
        let mut budget = Budget::default();
        let key = (MatchId(900001), Timestamp::from_millis(1));
        budget.select(key);
        assert!(!budget.take(MatchId(1), true));
        for id in 2..(2 + u64::from(MAX_REQUESTS)) {
            assert!(budget.take(MatchId(id), false));
        }
        budget.select(key);
        assert!(!budget.take(MatchId(2), false));
        assert!(!budget.take(MatchId(100), false));
        budget.select((MatchId(900002), Timestamp::from_millis(2)));
        assert!(budget.take(MatchId(100), false));
        budget.stopped = true;
        assert!(!budget.take(MatchId(101), false));
    }
}
