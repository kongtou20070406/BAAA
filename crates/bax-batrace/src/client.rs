//! HTTP 客户端。

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::time::Instant;

use bax_core::{MatchId, PlayerId};
use reqwest::header::{ACCEPT, CONTENT_TYPE, HeaderMap, HeaderValue, RETRY_AFTER};
use reqwest::{Response, StatusCode};
use serde::de::DeserializeOwned;

use crate::DEFAULT_BASE_URL;

pub mod replay;
mod upstream;
use crate::error::ApiError;
use crate::model::{
    MatchInfo, MatchReportResponse, PlayerInfoResponse, PlayerMatchesResponse, UnitsResponse,
};
pub use upstream::{SourceCheck, UpstreamConfig};

/// 客户端配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientConfig {
    /// 站点地址，不带末尾的斜杠。
    pub base_url: String,
    /// 主源；设为 None 时仅使用 BATrace。
    pub upstream: Option<UpstreamConfig>,
    /// 应用标识，同时用作 `User-Agent` 的产品名和 `X-Client` 的值。
    ///
    /// 原型发现不带清晰标识的请求会被站点以 403 拒绝，所以每个请求都带上它。
    pub client_name: String,
    pub client_version: String,
    /// 一般请求的超时。
    pub timeout: Duration,
    /// 单个玩家资料请求的超时。开局时要并发查询十名玩家，
    /// 这个值短一些，一个卡住的请求才不会拖住整批。
    pub player_info_timeout: Duration,
    /// 是否走系统代理。默认不走：原型的经验是经过代理访问这个站点容易变慢或被拒绝。
    pub use_system_proxy: bool,
}

impl Default for ClientConfig {
    fn default() -> Self {
        ClientConfig {
            base_url: DEFAULT_BASE_URL.to_owned(),
            upstream: Some(UpstreamConfig::default()),
            client_name: "BAX".to_owned(),
            client_version: env!("CARGO_PKG_VERSION").to_owned(),
            timeout: Duration::from_secs(15),
            player_info_timeout: Duration::from_secs(8),
            use_system_proxy: false,
        }
    }
}

/// 一次成功的响应：解析后的结构，加上原始 JSON 文本。
///
/// 原文留给存储层归档。结构里没有列出的字段因此不会丢，以后口径变了也能重新解析。
#[derive(Debug, Clone, PartialEq)]
pub struct Fetched<T> {
    pub data: T,
    pub raw: String,
}

#[derive(Debug, Default)]
struct SharedRequests {
    cooldowns: HashMap<String, (Instant, ApiError)>,
    cache: HashMap<String, upstream::CacheSlot>,
}

/// BATrace 客户端。克隆的代价很低，内部共用同一个连接池与代理模式，热切换代理后所有后台任务立即生效。
#[derive(Debug, Clone)]
pub struct BatraceClient {
    http: Arc<RwLock<reqwest::Client>>,
    use_system_proxy: Arc<AtomicBool>,
    client_name: String,
    client_version: String,
    shared: Arc<Mutex<SharedRequests>>,
    base_url: String,
    player_info_timeout: Duration,
    upstream: Option<UpstreamConfig>,
    timeout: Duration,
    checks: upstream::CheckCache,
}

fn build_http_client(
    client_name: &str,
    client_version: &str,
    timeout: Duration,
    use_system_proxy: bool,
) -> Result<reqwest::Client, ApiError> {
    let mut headers = HeaderMap::new();
    headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
    headers.insert(
        "X-Client",
        HeaderValue::from_str(client_name)
            .map_err(|_| ApiError::Config("应用标识含有非法字符".to_owned()))?,
    );
    let mut builder = reqwest::Client::builder()
        .user_agent(format!("{client_name}/{client_version} (+local tool)"))
        .default_headers(headers)
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(10)));
    if !use_system_proxy {
        builder = builder.no_proxy();
    }
    builder
        .build()
        .map_err(|err| ApiError::Config(err.to_string()))
}

impl BatraceClient {
    pub fn new(config: ClientConfig) -> Result<Self, ApiError> {
        if let Some(upstream) = &config.upstream {
            upstream.validate()?;
        }
        let base_url = config.base_url.trim_end_matches('/').to_owned();
        if !(base_url.starts_with("https://") || base_url.starts_with("http://")) {
            return Err(ApiError::Config(format!("地址不合法：{base_url}")));
        }
        let http = build_http_client(
            &config.client_name,
            &config.client_version,
            config.timeout,
            config.use_system_proxy,
        )?;
        Ok(BatraceClient {
            http: Arc::new(RwLock::new(http)),
            use_system_proxy: Arc::new(AtomicBool::new(config.use_system_proxy)),
            client_name: config.client_name,
            client_version: config.client_version,
            shared: Arc::new(Mutex::new(SharedRequests::default())),
            base_url,
            player_info_timeout: config.player_info_timeout,
            upstream: config.upstream,
            timeout: config.timeout,
            checks: Arc::new(tokio::sync::Mutex::new(None)),
        })
    }

    pub(super) fn http(&self) -> reqwest::Client {
        self.http.read().expect("http client").clone()
    }

    pub fn use_system_proxy(&self) -> bool {
        self.use_system_proxy.load(Ordering::Relaxed)
    }

    /// 立即重建底层 HTTP 连接池并切换系统代理模式，同步清空退避冷却与 30 秒数据源检查缓存。
    pub async fn set_use_system_proxy(&self, enabled: bool) -> Result<(), ApiError> {
        let next = build_http_client(
            &self.client_name,
            &self.client_version,
            self.timeout,
            enabled,
        )?;
        *self.http.write().expect("http client") = next;
        self.use_system_proxy.store(enabled, Ordering::SeqCst);
        self.shared.lock().expect("request state").cooldowns.clear();
        *self.checks.lock().await = None;
        tracing::info!(use_system_proxy = enabled, "已切换数据源系统代理设置");
        Ok(())
    }

    /// 格式化展示给用户的请求错误：未开系统代理且超时时补充代理引导提示。
    pub fn format_error(&self, err: &ApiError) -> String {
        if matches!(err, ApiError::Timeout) && !self.use_system_proxy() {
            "请求超时（若使用代理软件，请在「设置 → 数据源」开启「使用系统代理」）".to_owned()
        } else {
            err.to_string()
        }
    }

    /// 玩家资料、累计统计和近期比赛 ID。站点没有这名玩家时返回 [`ApiError::NotFound`]。
    pub async fn player_info(&self, id: PlayerId) -> Result<Fetched<PlayerInfoResponse>, ApiError> {
        if self.upstream.is_some() {
            return self.combined_player(id).await;
        }
        let fetched: Fetched<PlayerInfoResponse> = self
            .get(
                "players.info",
                &format!("/api/players/info?stbid={id}"),
                Some(self.player_info_timeout),
            )
            .await?;
        if fetched.data.info.is_none() {
            return Err(ApiError::NotFound);
        }
        Ok(fetched)
    }

    /// Trace Express 按玩家 ID 返回的当前被标记次数，撤销后可减少。
    pub async fn player_trace_count(&self, id: PlayerId) -> Result<u32, ApiError> {
        #[derive(serde::Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct TraceResponse {
            trace_count: u32,
        }
        let response: Fetched<TraceResponse> = self
            .get(
                "players.trace",
                &format!("/api/players/{id}/trace"),
                Some(self.player_info_timeout),
            )
            .await?;
        Ok(response.data.trace_count)
    }

    /// 与网站共用的搜索接口，原样传递昵称、玩家 ID 或 Steam64。
    pub async fn search_players(
        &self,
        query: &str,
    ) -> Result<Fetched<crate::model::PlayerSearchResponse>, ApiError> {
        let mut url = reqwest::Url::parse("https://localhost/api/players/search")
            .map_err(|_| ApiError::Config("无效搜索地址".into()))?;
        url.query_pairs_mut()
            .append_pair("q", query)
            .append_pair("limit", "50");
        let path = format!("{}?{}", url.path(), url.query().unwrap_or_default());
        self.get("players.search", &path, Some(self.player_info_timeout))
            .await
    }

    /// 玩家的比赛摘要，按时间从新到旧分页。
    pub async fn player_matches(
        &self,
        id: PlayerId,
        offset: u32,
        limit: u32,
    ) -> Result<Fetched<PlayerMatchesResponse>, ApiError> {
        self.get(
            "players.matches",
            &format!("/api/players/matches?stbid={id}&offset={offset}&limit={limit}"),
            None,
        )
        .await
    }

    /// 完整战报。比赛尚未收录、或者战报还是空壳时返回 [`ApiError::NotFound`]。
    pub async fn match_report(&self, id: MatchId) -> Result<Fetched<MatchInfo>, ApiError> {
        if self.upstream.is_some() {
            return self.combined_report(id).await;
        }
        let fetched: Fetched<MatchReportResponse> = self
            .get("match", &format!("/api/match?matchid={id}"), None)
            .await?;
        match fetched.data.match_info {
            Some(info) if !info.is_empty() => Ok(Fetched {
                data: info,
                raw: fetched.raw,
            }),
            _ => Err(ApiError::NotFound),
        }
    }

    /// 单位目录。
    pub async fn units(&self) -> Result<Fetched<UnitsResponse>, ApiError> {
        self.get("units", "/api/units", None).await
    }

    /// 专精目录。响应结构尚未确认，先按原样返回。
    pub async fn specializations(&self) -> Result<Fetched<serde_json::Value>, ApiError> {
        self.get("specializations", "/api/dek/specializations", None)
            .await
    }

    /// `endpoint` 是写进诊断日志的端点类别。路径里有玩家 ID，不进诊断日志（ADR-0007）。
    async fn get<T: DeserializeOwned>(
        &self,
        endpoint: &'static str,
        path: &str,
        timeout: Option<Duration>,
    ) -> Result<Fetched<T>, ApiError> {
        self.fetch_at("batrace", &self.base_url, endpoint, path, timeout)
            .await
    }
}

fn transport_error(err: reqwest::Error) -> ApiError {
    if err.is_timeout() {
        ApiError::Timeout
    } else {
        // 仅提供传输阶段和系统错误类别，不把请求地址或玩家 ID 写入诊断。
        use std::error::Error;
        let stage = if err.is_connect() {
            "无法连接数据源"
        } else {
            "与数据源的连接已中断"
        };
        let mut cause = err.source();
        while let Some(error) = cause {
            if let Some(io) = error.downcast_ref::<std::io::Error>() {
                return ApiError::Network(format!("{stage}（{}）", io.kind()));
            }
            cause = error.source();
        }
        ApiError::Network(stage.into())
    }
}

fn status_error(status: StatusCode, response: &Response) -> ApiError {
    match status {
        StatusCode::TOO_MANY_REQUESTS => ApiError::RateLimited {
            retry_after: response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<u64>().ok())
                .map(Duration::from_secs),
        },
        StatusCode::NOT_FOUND => ApiError::NotFound,
        s if s.is_server_error() => ApiError::Server { status: s.as_u16() },
        s => ApiError::Rejected { status: s.as_u16() },
    }
}

#[cfg(test)]
mod tests;
