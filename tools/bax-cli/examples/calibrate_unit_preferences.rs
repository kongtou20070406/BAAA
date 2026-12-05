//! Measure the distribution of players' mean deployment value shares on a private snapshot.
use anyhow::{Context, Result};
use bax_core::PlayerId;
use bax_store::Store;
use rusqlite::{Connection, OpenFlags};
use std::path::PathBuf;

fn percentile(sorted: &[f64], fraction: f64) -> f64 {
    let pos = (sorted.len() - 1) as f64 * fraction;
    let lo = sorted[pos.floor() as usize];
    lo + pos.fract() * (sorted[pos.ceil() as usize] - lo)
}

fn main() -> Result<()> {
    let db = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .context("expected path to bax.db")?,
    );
    let temp = tempfile::tempdir()?;
    let copy = temp.path().join("bax.db");
    Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?.backup(
        rusqlite::MAIN_DB,
        &copy,
        None,
    )?;
    let store = Store::open(&copy)?;
    let conn = Connection::open_with_flags(&copy, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let ranked: i64 = conn.query_row(
        "SELECT COUNT(*) FROM classified_reports WHERE mode='ranked'",
        [],
        |r| r.get(0),
    )?;
    let mut q = conn.prepare(
        "SELECT DISTINCT player_id FROM report_player_units WHERE model_values IS NOT NULL",
    )?;
    let ids = q
        .query_map([], |r| Ok(PlayerId(r.get::<_, i64>(0)? as u64)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let stats = bax_engine::cached_unit_preferences(&store, &ids)?;
    println!(
        "ranked={ranked} players={} player_games={} single_game_players={}",
        stats.len(),
        stats.values().map(|p| u64::from(p.games)).sum::<u64>(),
        stats.values().filter(|p| p.games == 1).count()
    );
    for class in stats
        .values()
        .next()
        .context("no eligible players")?
        .percents
        .keys()
    {
        let mut samples: Vec<_> = stats.values().map(|s| s.percents[class]).collect();
        samples.sort_by(f64::total_cmp);
        println!(
            "{class:?} {} {} {}",
            percentile(&samples, 0.1),
            percentile(&samples, 0.5),
            percentile(&samples, 0.9)
        );
    }
    Ok(())
}
