//! 引擎配置与数据文件位置。

use std::env;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bax_batrace::ClientConfig;
use bax_core::TrackerConfig;
use bax_gamelog::LogZone;
use bax_store::{CACHE_FILE_NAME, STORE_FILE_NAME};

/// 引擎配置。
#[derive(Debug, Clone)]
pub struct EngineConfig {
    /// 游戏日志目录。`None` 时先看用户保存的设置，再自动定位，找不到就每隔一段时间重试。
    pub log_dir: Option<PathBuf>,
    /// 长期库文件。
    pub store_path: PathBuf,
    pub api: ClientConfig,
    pub tracker: TrackerConfig,
    /// 把日志里的本地时间换算成 UTC 时使用的时区。
    pub log_zone: LogZone,
    /// 多久读一次日志。
    pub log_poll_interval: Duration,
    /// 找不到日志目录时，多久重新找一次。
    pub log_discovery_interval: Duration,
    /// 多久检查一次由时间触发的变化：准备阶段结束、失败后的重试、限流暂停结束。
    pub tick_interval: Duration,
    /// 同时进行的玩家资料请求数。原型实测 5 路并发查完 10 人约 6.4 秒，3 路偶尔被单个慢请求拖到 25 秒。
    pub fetch_concurrency: usize,
    /// 暂时性失败后，各次重试前的等待时间；长度就是最多重试的次数。
    pub retry_delays: Vec<Duration>,
    /// 被限流而站点没有说明要等多久时，暂停全部请求的时间。
    pub rate_limit_pause: Duration,
    /// 提醒到点后多长时间内仍算按时，毫秒。超过这段时间才第一次检查到的记为错过，不补发。
    pub reminder_grace_ms: i64,
    /// 比赛结束后等战报：从结束算起的各个尝试时间点，过了最后一个就放弃。
    pub report_schedule: Vec<Duration>,
    /// 没打起来的比赛（计时起点之后不到一分钟就结束）用的时间表。站点通常不收录这种比赛，少试几次。
    pub report_schedule_unplayed: Vec<Duration>,
    /// 战报队列没有新消息时多久检查一次。
    pub report_poll_interval: Duration,
    /// 战后归档两次请求之间至少隔多久。
    pub report_spacing: Duration,
    /// 启动时补上多久以内结束、还没有战报的比赛。
    pub report_catch_up: Duration,
    /// 单位目录多久刷新一次。
    pub catalog_max_age: Duration,
}

impl EngineConfig {
    /// 以数据目录为基础的默认配置。
    pub fn new(data_dir: &Path) -> Self {
        EngineConfig {
            log_dir: None,
            store_path: store_path(data_dir),
            api: ClientConfig::default(),
            tracker: TrackerConfig::default(),
            log_zone: LogZone::System,
            log_poll_interval: Duration::from_millis(500),
            log_discovery_interval: Duration::from_secs(5),
            tick_interval: Duration::from_secs(1),
            fetch_concurrency: 5,
            retry_delays: vec![Duration::from_secs(12), Duration::from_secs(24)],
            rate_limit_pause: Duration::from_secs(30),
            reminder_grace_ms: bax_core::reminder::DEFAULT_GRACE_MS,
            // 验证 3：战报几乎实时收录，结束后 2 分钟内都已取到；后面的时间点覆盖站点偶尔的延迟或宕机
            report_schedule: [Duration::from_secs(3), Duration::from_secs(10)]
                .into_iter()
                .chain(minutes(&[1, 3, 10, 30, 60, 180, 720, 1440]))
                .collect(),
            report_schedule_unplayed: minutes(&[1, 5, 15]),
            report_poll_interval: Duration::from_secs(30),
            report_spacing: Duration::from_millis(1500),
            report_catch_up: Duration::from_secs(3 * 24 * 3600),
            catalog_max_age: Duration::from_secs(7 * 24 * 3600),
        }
    }
}

fn minutes(points: &[u64]) -> Vec<Duration> {
    points.iter().map(|m| Duration::from_secs(m * 60)).collect()
}

/// 显式数据目录优先。便携包及已搬到程序旁的旧库使用相邻的 data。
pub fn default_data_dir() -> Option<PathBuf> {
    let non_empty = |name: &str| {
        env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let exe = env::current_exe().ok();
    let app_data = non_empty("LOCALAPPDATA")
        .or_else(|| non_empty("HOME").map(|home| home.join(".local/share")));
    resolve_data_dir(
        non_empty("BAAA_DATA_DIR").or_else(|| non_empty("BAX_DATA_DIR")),
        exe.as_deref().and_then(Path::parent),
        app_data,
    )
}

fn resolve_data_dir(
    explicit: Option<PathBuf>,
    executable_dir: Option<&Path>,
    app_data: Option<PathBuf>,
) -> Option<PathBuf> {
    explicit
        .or_else(|| {
            let dir = executable_dir?;
            let data = dir.join("data");
            (dir.join("baaa.portable").is_file()
                || dir.join("bax.portable").is_file()
                || store_path(&data).is_file())
            .then_some(data)
        })
        .or_else(|| app_data.map(|dir| dir.join("BAAA")))
}

/// 数据目录下的长期库文件。
pub fn store_path(data_dir: &Path) -> PathBuf {
    data_dir.join(STORE_FILE_NAME)
}

/// 数据目录下的缓存库文件，单独放在一个子目录里，整个删掉也不影响长期数据。
pub fn cache_path(data_dir: &Path) -> PathBuf {
    data_dir.join("cache").join(CACHE_FILE_NAME)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_core::{PlayerId, Timestamp};
    use bax_store::Store;
    use std::fs;

    #[test]
    fn portable_notes_survive_relocation_and_direct_launch() {
        let temp = tempfile::tempdir().expect("临时目录");
        let old = temp.path().join("旧 版本");
        let new = temp.path().join("新 版本");
        let system = temp.path().join("local");
        fs::create_dir(&old).expect("旧目录");
        fs::create_dir(&new).expect("新目录");
        let resolve =
            |dir: &Path| resolve_data_dir(None, Some(dir), Some(system.clone())).expect("目录");
        assert_eq!(resolve(&old), system.join("BAAA"));
        fs::write(old.join("baaa.portable"), []).expect("便携标志");
        assert_eq!(resolve(&old), old.join("data"));
        let id = PlayerId(101);
        {
            let mut store = Store::open(&store_path(&resolve(&old))).expect("便携库");
            store
                .set_note(id, "搬迁前的备注", Timestamp::from_millis(123))
                .expect("写备注");
        }
        // 只搬旧 data，新目录中的 EXE 没有启动脚本、标志或环境变量。
        fs::rename(old.join("data"), new.join("data")).expect("移动旧库");
        let store = Store::open(&store_path(&resolve(&new))).expect("直接启动");
        assert_eq!(
            store.note(id).expect("查询").expect("备注").body,
            "搬迁前的备注"
        );
        let custom = temp.path().join("自选目录");
        assert_eq!(
            resolve_data_dir(Some(custom.clone()), Some(&new), None),
            Some(custom)
        );
    }
}
