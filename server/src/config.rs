//! Configuration: `.env`, the data folder and its layout, read once at start.

use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::layout::{self, LayoutNote};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Whose `X-Forwarded-*` headers to believe (TRUST_PROXY).
#[derive(Debug, Clone)]
pub enum ProxyTrust {
    None,
    Any,
    /// Loopback by default: a proxy on this machine (nginx, Caddy).
    Loopback,
    /// Addresses and ranges, plus the names loopback, linklocal and uniquelocal.
    List(Vec<ProxyRule>),
}

#[derive(Debug, Clone)]
pub enum ProxyRule {
    Loopback,
    LinkLocal,
    UniqueLocal,
    Net(IpAddr, u8),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub install_dir: PathBuf,
    pub port: u16,
    pub host: String,
    pub log_level: String,
    pub storage_dir: PathBuf,
    pub legacy_storage: bool,
    pub db_path: PathBuf,
    pub box_dir: PathBuf,
    pub trove_db_path: PathBuf,
    pub users_dir: PathBuf,
    pub thumbs_dir: PathBuf,
    pub private_dir: PathBuf,
    pub layout_notes: Vec<LayoutNote>,
    pub temp_dir: PathBuf,
    pub backups_dir: PathBuf,
    pub import_dir: PathBuf,
    pub trash_days: i64,
    pub disk_reserve_bytes: u64,
    pub token_ttl: Duration,
    pub trust_proxy: ProxyTrust,
    pub public_url: String,
    pub cors_origins: Vec<String>,
    pub master_key: Vec<u8>,
    pub jwt_secret: String,
    pub sqlite_wal: bool,
}

impl Config {
    /// The data folder of one of the other apps (`tasks`).
    pub fn app_data_dir(&self, id: &str) -> PathBuf {
        self.storage_dir.join(id)
    }

    /// Where the page files are: `hub/`, `apps/trove/public`, `apps/tasks/public`.
    pub fn web(&self, rel: &str) -> PathBuf {
        self.install_dir.join(rel)
    }

    /// Load `.env` and the environment; moves an older data folder into place.
    pub fn load() -> Self {
        let install_dir = find_install_dir();
        let _ = dotenvy::from_path(install_dir.join(".env"));
        let no_restore = env("AKB_NO_RESTORE").as_deref() == Some("1");
        let (storage_dir, legacy_storage) = resolve_storage(&install_dir);
        let lay = layout::prepare(&storage_dir, !no_restore);
        let cfg = Config {
            port: env("PORT").and_then(|p| p.parse().ok()).filter(|p| *p > 0).unwrap_or(3000),
            host: env("HOST").unwrap_or_else(|| "0.0.0.0".into()),
            log_level: env("LOG_LEVEL").unwrap_or_else(|| "warn".into()),
            db_path: storage_dir.join("akulavbox.db"),
            trove_db_path: lay.box_dir.join("trove.db"),
            box_dir: lay.box_dir,
            users_dir: lay.users_dir,
            thumbs_dir: lay.thumbs_dir,
            private_dir: lay.private_dir,
            layout_notes: lay.notes,
            temp_dir: storage_dir.join("temp"),
            backups_dir: storage_dir.join("backups"),
            import_dir: storage_dir.join("import-staging"),
            trash_days: env("TRASH_DAYS").and_then(|v| v.parse::<i64>().ok()).unwrap_or(30).max(1),
            disk_reserve_bytes: env("DISK_RESERVE_MB").and_then(|v| v.parse::<f64>().ok()).unwrap_or(512.0).max(0.0) as u64 * 1024 * 1024,
            token_ttl: parse_duration(&env("TOKEN_TTL").unwrap_or_else(|| "7d".into())).unwrap_or(Duration::from_secs(7 * 86400)),
            trust_proxy: proxy_trust(env("TRUST_PROXY").as_deref()),
            public_url: env("PUBLIC_URL").unwrap_or_default().trim_end_matches('/').to_owned(),
            cors_origins: env("CORS_ORIGIN")
                .unwrap_or_default()
                .split(',')
                .map(|s| s.trim().trim_end_matches('/').to_owned())
                .filter(|s| !s.is_empty())
                .collect(),
            master_key: env("MASTER_KEY").unwrap_or_default().into_bytes(),
            jwt_secret: env("JWT_SECRET").unwrap_or_default(),
            sqlite_wal: env("SQLITE_WAL").as_deref() != Some("0"),
            install_dir,
            storage_dir,
            legacy_storage,
        };
        for dir in [&cfg.storage_dir, &cfg.users_dir, &cfg.temp_dir, &cfg.thumbs_dir] {
            let _ = std::fs::create_dir_all(dir);
        }
        cfg
    }

    /// Problems that stop the start, and warnings, as readable sentences.
    pub fn validate(&self) -> (Vec<String>, Vec<String>) {
        let mut problems = Vec::new();
        let mut warnings = Vec::new();
        let key = env("MASTER_KEY");
        match &key {
            None => problems.push("MASTER_KEY is not set. Copy .env.example to .env and set a 32-character key.".into()),
            Some(k) if k.len() != 32 => problems.push(format!("MASTER_KEY must be exactly 32 bytes (it is {}).", k.len())),
            _ => {}
        }
        match env("JWT_SECRET") {
            None => problems.push("JWT_SECRET is not set. Use a long random string.".into()),
            Some(s) if s == "change-me" || s.chars().count() < 16 => {
                warnings.push("JWT_SECRET is short or still the example value. Use a long random string.".into())
            }
            _ => {}
        }
        if key.as_deref() == Some("change-me-to-exactly-32-chars!!!") {
            warnings.push("MASTER_KEY is still the example value. Anyone with the example key could decrypt your files.".into());
        }
        warnings.extend(self.layout_notes.iter().filter(|n| n.warn).map(|n| n.text.clone()));
        if self.legacy_storage {
            warnings.push(format!(
                "Using the old storage folder {}. Move it to {} (or set STORAGE_DIR) while the server is stopped.",
                self.storage_dir.display(),
                self.install_dir.join("data").display()
            ));
        }
        (problems, warnings)
    }

    /// The master key as an AES-256 key (validated to be 32 bytes at start).
    pub fn key(&self) -> [u8; 32] {
        let mut k = [0u8; 32];
        let n = self.master_key.len().min(32);
        k[..n].copy_from_slice(&self.master_key[..n]);
        k
    }
}

/// A non-empty environment variable.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// A number from the environment, with a default.
pub fn env_num<T: std::str::FromStr>(name: &str, default: T) -> T {
    env(name).and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// The folder holding `hub/` and `apps/`: APP_DIR, the working folder, or one above the binary.
fn find_install_dir() -> PathBuf {
    if let Some(d) = env("APP_DIR") {
        return PathBuf::from(d);
    }
    let looks_right = |p: &Path| p.join("hub").is_dir() && p.join("apps").is_dir();
    if let Ok(cwd) = std::env::current_dir() {
        for p in cwd.ancestors() {
            if looks_right(p) {
                return p.to_path_buf();
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        for p in exe.ancestors().skip(1) {
            if looks_right(p) {
                return p.to_path_buf();
            }
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

/// STORAGE_DIR (or DATA_DIR) wins; otherwise data/ in the app folder. Versions before 3.0 used
/// storage/: an install that still has one (and no data/) keeps using it, so an upgrade never comes up empty.
fn resolve_storage(install: &Path) -> (PathBuf, bool) {
    if let Some(d) = env("STORAGE_DIR").or_else(|| env("DATA_DIR")) {
        let p = PathBuf::from(d);
        let abs = if p.is_absolute() { p } else { std::env::current_dir().unwrap_or_default().join(p) };
        return (abs, false);
    }
    let data = install.join("data");
    let cwd = std::env::current_dir().unwrap_or_default();
    for legacy in [cwd.join("storage"), install.join("storage")] {
        if !data.exists() && legacy.join("akulavbox.db").exists() {
            return (legacy, true);
        }
    }
    (data, false)
}

fn proxy_trust(v: Option<&str>) -> ProxyTrust {
    let s = v.unwrap_or("").trim();
    if s.is_empty() {
        return ProxyTrust::Loopback;
    }
    match s.to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => return ProxyTrust::Any,
        "0" | "false" | "no" | "off" => return ProxyTrust::None,
        _ => {}
    }
    let rules = s
        .split(',')
        .filter_map(|part| {
            let p = part.trim();
            match p.to_ascii_lowercase().as_str() {
                "loopback" => Some(ProxyRule::Loopback),
                "linklocal" => Some(ProxyRule::LinkLocal),
                "uniquelocal" => Some(ProxyRule::UniqueLocal),
                _ => {
                    let (addr, bits) = p.split_once('/').map_or((p, None), |(a, b)| (a, b.parse().ok()));
                    let ip: IpAddr = addr.parse().ok()?;
                    let max = if ip.is_ipv4() { 32 } else { 128 };
                    Some(ProxyRule::Net(ip, bits.unwrap_or(max).min(max)))
                }
            }
        })
        .collect();
    ProxyTrust::List(rules)
}

/// "7d", "12h", "30m", "45s", "1500ms" or a number of seconds, as jsonwebtoken's expiresIn reads it.
pub fn parse_duration(s: &str) -> Option<Duration> {
    let s = s.trim();
    if let Ok(n) = s.parse::<u64>() {
        return Some(Duration::from_secs(n));
    }
    let split = s.find(|c: char| !(c.is_ascii_digit() || c == '.'))?;
    let (num, unit) = s.split_at(split);
    let n: f64 = num.parse().ok()?;
    let secs = match unit.trim().to_ascii_lowercase().as_str() {
        "ms" => n / 1000.0,
        "s" | "sec" | "secs" | "second" | "seconds" => n,
        "m" | "min" | "mins" | "minute" | "minutes" => n * 60.0,
        "h" | "hr" | "hrs" | "hour" | "hours" => n * 3600.0,
        "d" | "day" | "days" => n * 86400.0,
        "w" | "week" | "weeks" => n * 7.0 * 86400.0,
        "y" | "year" | "years" => n * 365.25 * 86400.0,
        _ => return None,
    };
    Some(Duration::from_secs_f64(secs))
}

impl ProxyTrust {
    /// Do we believe forwarded headers from a connection coming from `ip`?
    pub fn trusts(&self, ip: IpAddr) -> bool {
        match self {
            ProxyTrust::None => false,
            ProxyTrust::Any => true,
            ProxyTrust::Loopback => ip.is_loopback() || is_mapped_loopback(ip),
            ProxyTrust::List(rules) => rules.iter().any(|r| r.matches(ip)),
        }
    }
}

fn is_mapped_loopback(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()))
}

impl ProxyRule {
    fn matches(&self, ip: IpAddr) -> bool {
        let ip = match ip {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(ip, IpAddr::V4),
            v4 => v4,
        };
        match self {
            ProxyRule::Loopback => ip.is_loopback(),
            ProxyRule::LinkLocal => match ip {
                IpAddr::V4(v4) => v4.is_link_local(),
                IpAddr::V6(v6) => (v6.segments()[0] & 0xffc0) == 0xfe80,
            },
            ProxyRule::UniqueLocal => match ip {
                IpAddr::V4(v4) => v4.is_private(),
                IpAddr::V6(v6) => (v6.segments()[0] & 0xfe00) == 0xfc00,
            },
            ProxyRule::Net(net, bits) => in_net(ip, *net, *bits),
        }
    }
}

fn in_net(ip: IpAddr, net: IpAddr, bits: u8) -> bool {
    match (ip, net) {
        (IpAddr::V4(a), IpAddr::V4(b)) => {
            let mask = if bits == 0 { 0 } else { u32::MAX << (32 - u32::from(bits)) };
            (u32::from(a) & mask) == (u32::from(b) & mask)
        }
        (IpAddr::V6(a), IpAddr::V6(b)) => {
            let mask = if bits == 0 { 0 } else { u128::MAX << (128 - u32::from(bits)) };
            (u128::from(a) & mask) == (u128::from(b) & mask)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_read_like_jsonwebtoken() {
        assert_eq!(parse_duration("7d"), Some(Duration::from_secs(604_800)));
        assert_eq!(parse_duration("12h"), Some(Duration::from_secs(43_200)));
        assert_eq!(parse_duration("90"), Some(Duration::from_secs(90)));
        assert_eq!(parse_duration("soon"), None);
    }

    #[test]
    fn proxy_lists() {
        let t = proxy_trust(Some("10.0.0.0/8, loopback"));
        assert!(t.trusts("10.1.2.3".parse().unwrap()));
        assert!(t.trusts("127.0.0.1".parse().unwrap()));
        assert!(!t.trusts("192.168.1.1".parse().unwrap()));
        assert!(proxy_trust(None).trusts("::1".parse().unwrap()));
    }
}
