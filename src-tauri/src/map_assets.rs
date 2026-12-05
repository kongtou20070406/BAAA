//! The HUD reader and the camera solver use the same version of the map.

use bax_core::{MatchId, Phase, Team};
use bax_engine::{MatchMode, Snapshot};

pub(crate) struct ActiveMap<'a> {
    pub id: MatchId,
    pub name: &'a str,
    pub replay: bool,
    pub layout: String,
}

pub(crate) fn active_map(snapshot: &Snapshot) -> Option<ActiveMap<'_>> {
    if let Some(replay) = &snapshot.replay {
        return Some(ActiveMap {
            id: replay.match_id,
            name: replay.map.as_deref()?,
            replay: true,
            layout: team_layout(replay.players.iter().map(|player| Some(player.team))),
        });
    }
    let current = snapshot.current.as_ref()?;
    if !matches!(current.phase, Phase::Deployment | Phase::InBattle) {
        return None;
    }
    Some(ActiveMap {
        id: current.match_id,
        name: current.map.as_deref()?,
        replay: false,
        layout: if current.mode == MatchMode::Ranked || !current.roster_known {
            "matchmaking".to_owned()
        } else {
            team_layout(current.players.iter().map(|player| player.team))
        },
    })
}

fn team_layout(teams: impl IntoIterator<Item = Option<Team>>) -> String {
    let (mut alpha, mut bravo) = (0, 0);
    for team in teams {
        match team {
            Some(Team::Alpha) => alpha += 1,
            Some(Team::Bravo) => bravo += 1,
            Some(Team::Spectators) => (),
            None => return "matchmaking".to_owned(),
        }
    }
    if (1..=5).contains(&alpha) && (1..=5).contains(&bravo) {
        format!("{alpha}v{bravo}")
    } else {
        "matchmaking".to_owned()
    }
}

pub(crate) fn map_key(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    let mut parts: Vec<_> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|p| !p.is_empty())
        .collect();
    while parts.last().is_some_and(|part| {
        matches!(
            *part,
            "network" | "skirmish" | "ranked" | "matchmaking" | "coop" | "pve" | "mp"
        )
    }) {
        parts.pop();
    }
    parts.concat()
}

#[cfg(windows)]
pub(crate) fn read(app: &tauri::AppHandle, path: &str) -> Result<Vec<u8>, String> {
    if tauri::is_dev() {
        return std::fs::read(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../public")
                .join(path),
        )
        .map_err(|e| format!("{path}: {e}"));
    }
    app.asset_resolver()
        .get(path.to_owned())
        .map(|asset| asset.bytes)
        .ok_or_else(|| format!("缺少地图资源 {path}"))
}
