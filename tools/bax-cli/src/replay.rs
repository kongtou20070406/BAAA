//! `bax replay-scene`：把回放压缩包整理成回放场景 JSON，写进 .local/replay-scenes 供预览页读取。

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, Result, anyhow};
use serde_json::{Value, json};

pub fn scene(archive: &Path, out: &Path) -> Result<()> {
    let started = Instant::now();
    let scene = bax_engine::replay_scene::read(archive).map_err(|e| anyhow!(e))?;
    let elapsed = started.elapsed();
    std::fs::create_dir_all(out).with_context(|| format!("创建 {}", out.display()))?;
    let name = format!("{}.json", scene.match_id);
    let bytes = serde_json::to_vec(&scene)?;
    std::fs::write(out.join(&name), &bytes)?;

    let index_path = out.join("index.json");
    let mut index: BTreeMap<u64, Value> = match std::fs::read(&index_path) {
        Ok(raw) => serde_json::from_slice::<Vec<Value>>(&raw)?
            .into_iter()
            .filter_map(|v| Some((v["match"].as_u64()?, v)))
            .collect(),
        Err(_) => BTreeMap::new(),
    };
    index.insert(
        scene.match_id.0,
        json!({"match": scene.match_id, "map": scene.map, "mapName": scene.map_name, "duration": scene.duration, "file": name}),
    );
    std::fs::write(
        &index_path,
        serde_json::to_string_pretty(&index.into_values().collect::<Vec<_>>())?
            + "
",
    )?;

    let carried: usize = scene.units.iter().map(|u| u.carried.len()).sum();
    println!(
        "对局 {}（{}）：{} 个单位，{} 枚导弹，{} 次开火，{} 次击毁，{} 次目标区易手，{} 段搭载；{:.1} MB，整理用时 {} ms",
        scene.match_id,
        scene.map.as_deref().unwrap_or("未知地图"),
        scene.units.len(),
        scene.missiles.len(),
        scene.shots.len(),
        scene.deaths.len(),
        scene.control.len(),
        carried,
        bytes.len() as f64 / 1e6,
        elapsed.as_millis(),
    );
    Ok(())
}
