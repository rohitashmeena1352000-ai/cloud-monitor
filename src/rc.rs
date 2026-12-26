//! rclone RC client. No UI code here, so it can be reused in an Arke fork.
use base64::Engine;
use serde::{de::DeserializeOwned, Deserialize};
use std::time::Duration;

#[derive(Deserialize, Default, Clone)]
pub struct Config {
    #[serde(default)]
    pub user: String,
    #[serde(default)]
    pub pass: String,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Active {
    pub name: String,
    pub size: i64,
    pub bytes: i64,
    pub speed: f64,
    #[serde(rename = "speedAvg")]
    pub speed_avg: f64,
    pub eta: Option<f64>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct CoreStats {
    transferring: Vec<Active>,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Done {
    pub name: String,
    pub size: i64,
    pub error: String,
    pub checked: bool,
    pub completed_at: String,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Transferred {
    transferred: Vec<Done>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct DiskCache {
    pub uploads_in_progress: u64,
    pub uploads_queued: u64,
    #[serde(default)]
    pub errored_files: u64,
    #[serde(default)]
    pub bytes_used: u64,
    #[serde(default)]
    pub out_of_space: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct VfsStats {
    disk_cache: DiskCache,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct Queued {
    pub name: String,
    pub size: i64,
    pub uploading: bool,
    pub tries: u64,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Queue {
    #[serde(alias = "queued")]
    queue: Vec<Queued>,
}

#[derive(Clone)]
pub struct Snapshot {
    pub active: Vec<Active>,
    pub done: Vec<Done>,
    pub cache: DiskCache,
    pub queue: Vec<Queued>,
}

fn post<T: DeserializeOwned>(agent: &ureq::Agent, cfg: &Config, port: u16, path: &str) -> Result<T, String> {
    let login = base64::engine::general_purpose::STANDARD.encode(format!("{}:{}", cfg.user, cfg.pass));
    let mut req = agent.post(&format!("http://127.0.0.1:{port}/{path}"));
    if !cfg.user.is_empty() {
        req = req.set("Authorization", &format!("Basic {login}"));
    }
    match req.send_json(serde_json::json!({})) {
        Ok(r) => r.into_json().map_err(|e| format!("Unexpected reply from {path}: {e}")),
        Err(ureq::Error::Status(401 | 403, _)) => Err("Login rejected. Check config.json.".into()),
        Err(ureq::Error::Status(code, _)) => Err(format!("{path} returned error {code}")),
        Err(_) => Err("Offline. Is this mount running?".into()),
    }
}

pub fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(3)).build()
}

pub fn poll(agent: &ureq::Agent, cfg: &Config, port: u16) -> Result<Snapshot, String> {
    let stats: CoreStats = post(agent, cfg, port, "core/stats")?;
    let vfs: VfsStats = post(agent, cfg, port, "vfs/stats")?;
    // Older rclone versions have no vfs/queue; the counts above still work.
    let queue: Queue = post(agent, cfg, port, "vfs/queue").unwrap_or_default();
    let history: Transferred = post(agent, cfg, port, "core/transferred")?;
    let mut done: Vec<Done> = history.transferred.into_iter().filter(|d| !d.checked && !d.completed_at.starts_with("0001")).collect();
    done.reverse();
    Ok(Snapshot { active: stats.transferring, done, cache: vfs.disk_cache, queue: queue.queue })
}
