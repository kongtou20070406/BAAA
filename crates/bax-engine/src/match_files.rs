//! 按对局 ID 查找客户端日志。旧档案没有保存来源路径，首次定位时扫描游戏日志目录。
use bax_core::MatchId;
use bax_gamelog::{LogParser, parse::event_match_id, tail::list_log_files};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", content = "path", rename_all = "camelCase")]
pub enum MatchFile {
    GameLog(PathBuf),
    Report(PathBuf),
}

impl MatchFile {
    pub fn path(&self) -> &Path {
        match self {
            Self::GameLog(path) | Self::Report(path) => path,
        }
    }
}

#[derive(Debug)]
struct IndexedFile {
    size: u64,
    modified: SystemTime,
    matches: BTreeSet<MatchId>,
}

#[derive(Debug, Default)]
pub(crate) struct LogIndex(HashMap<PathBuf, IndexedFile>);

impl LogIndex {
    fn contains(&mut self, path: &Path, id: MatchId) -> io::Result<bool> {
        let meta = fs::metadata(path)?;
        let modified = meta.modified()?;
        if let Some(index) = self.0.get(path)
            && (index.size, index.modified) == (meta.len(), modified)
        {
            return Ok(index.matches.contains(&id));
        }
        let mut reader = BufReader::with_capacity(65536, File::open(path)?);
        let mut line = Vec::new();
        let mut parser = LogParser::new();
        let mut parsed = Vec::new();
        let mut matches = BTreeSet::new();
        while reader.read_until(b'\n', &mut line)? != 0 {
            let raw = line.strip_suffix(b"\n").unwrap_or(&line);
            parser.push_line(&String::from_utf8_lossy(raw), &mut parsed);
            matches.extend(parsed.drain(..).filter_map(|e| event_match_id(&e.event)));
            line.clear();
        }
        let found = matches.contains(&id);
        self.0.insert(
            path.to_owned(),
            IndexedFile {
                size: meta.len(),
                modified,
                matches,
            },
        );
        Ok(found)
    }

    pub(crate) fn locate(
        &mut self,
        id: MatchId,
        known: Vec<PathBuf>,
        dir: Option<&Path>,
    ) -> Option<PathBuf> {
        let mut checked = BTreeSet::new();
        let mut check = |path: &PathBuf| {
            checked.insert(path.clone()) && self.contains(path, id).unwrap_or(false)
        };
        if let Some(path) = known.into_iter().find(&mut check) {
            return Some(path);
        }
        list_log_files(dir?).ok()?.into_iter().rev().find(check)
    }
}

pub(crate) fn export_report(dir: &Path, id: MatchId, raw: &str) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("fight_{id}.json"));
    if !fs::read(&path).is_ok_and(|bytes| bytes == raw.as_bytes()) {
        let mut staged = tempfile::NamedTempFile::new_in(dir)?;
        staged.write_all(raw.as_bytes())?;
        staged.persist(&path)?;
    }
    Ok(path)
}
