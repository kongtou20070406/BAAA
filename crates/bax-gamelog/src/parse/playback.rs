use super::{LogEvent, LogTime, MatchId, PlayerId, RoomKind, Team, TimedEvent, key_values};
use bax_core::{ReplayMatch, RosterEntry};

#[derive(Debug)]
pub(super) enum RoomStream {
    Live,
    AwaitingRoster {
        id: MatchId,
        pending: Vec<TimedEvent>,
    },
    Playback(ReplayMatch),
    LeftPlayback,
}

impl RoomStream {
    pub(super) fn replay(&self) -> Option<&ReplayMatch> {
        match self {
            Self::Playback(replay) => Some(replay),
            _ => None,
        }
    }

    pub(super) fn leave_playback(&mut self) {
        if matches!(self, Self::Playback(_)) {
            *self = Self::LeftPlayback;
        }
    }

    pub(super) fn enter(&mut self, room: RoomKind, id: MatchId, message: &str) {
        if let Some(fields) = message.strip_prefix("[NET_ROOM] Network lifecycle | ") {
            let mut endpoints = [None; 4];
            for (key, value) in key_values(fields) {
                match key {
                    "ServerIp" => endpoints[0] = Some(value),
                    "ServerPort" => endpoints[1] = Some(value),
                    "ConnectionIp" => endpoints[2] = Some(value),
                    "ConnectionPort" => endpoints[3] = Some(value),
                    _ => {}
                }
            }
            *self = if room == RoomKind::GameRoom
                && endpoints == [Some("unknown"), Some("0"), Some("unknown"), Some("0")]
            {
                Self::AwaitingRoster {
                    id,
                    pending: Vec::new(),
                }
            } else {
                Self::Live
            };
        } else {
            // 结构化进房行之后紧跟同场简写。它不代表第二次进房。
            let same = match self {
                Self::Live => true,
                Self::AwaitingRoster { id: old, .. } => *old == id,
                Self::Playback(replay) => replay.match_id == id,
                Self::LeftPlayback => false,
            };
            if room == RoomKind::WaitingRoom || !same {
                *self = Self::Live;
            }
        }
    }

    pub(super) fn emit(&mut self, out: &mut Vec<TimedEvent>, at: LogTime, event: LogEvent) {
        let timed = TimedEvent { at, event };
        match self {
            Self::Live => out.push(timed),
            Self::LeftPlayback => {}
            Self::Playback(replay) => match timed.event {
                LogEvent::RoomExited {
                    room: RoomKind::GameRoom,
                    match_id,
                    ..
                } if match_id.is_none_or(|id| id == replay.match_id) => self.leave_playback(),
                LogEvent::LoadingStarted { map, .. } => replay.map = Some(map),
                LogEvent::PlayerList { players } => replay.players = replay_players(players),
                _ => {}
            },
            Self::AwaitingRoster { id, pending } => {
                if let LogEvent::PlayerList { players } = &timed.event {
                    if players.iter().any(replay_seat) {
                        let map = pending.iter().rev().find_map(|e| match &e.event {
                            LogEvent::LoadingStarted { map, .. } => Some(map.clone()),
                            _ => None,
                        });
                        *self = Self::Playback(ReplayMatch {
                            match_id: *id,
                            map,
                            players: replay_players(players.clone()),
                        });
                    } else {
                        out.append(pending);
                        out.push(timed);
                        *self = Self::Live;
                    }
                } else {
                    pending.push(timed);
                }
            }
        }
    }
}

pub(super) fn replay_seat(p: &RosterEntry) -> bool {
    p.id == PlayerId(i32::MAX as u64)
        && p.team == Team::Spectators
        && p.name.as_deref() == Some("Replay Spectator")
}

fn replay_players(mut players: Vec<RosterEntry>) -> Vec<RosterEntry> {
    players.retain(|p| !replay_seat(p));
    players
}
