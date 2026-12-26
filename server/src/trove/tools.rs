//! External tools for link downloads, installed by AkulavBox itself into data/tools/ so nothing has to
//! be set up by hand, on Windows or Linux:
//!   yt-dlp  official standalone build (github.com/yt-dlp/yt-dlp), kept up to date
//!   ffmpeg  static build from github.com/yt-dlp/FFmpeg-Builds (has the AV1 encoder)
//! Every download is checked against the SHA-256 list published with the release. YTDLP_PATH /
//! FFMPEG_PATH, or copies already on PATH, take precedence. AUTO_INSTALL_TOOLS=0 turns the installer off.
//!
//! Tools run below the server's priority (`nice` on Unix, a lower priority class on Windows), and a
//! path ending in .js runs with Node (the self-test's stand-ins).

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;

const YTDLP_BASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
const FFMPEG_BASE: &str = "https://github.com/yt-dlp/FFmpeg-Builds/releases/download/latest/";
const EXE: &str = if cfg!(windows) { ".exe" } else { "" };

#[derive(Default, Clone)]
pub struct InstallState {
    pub installing: bool,
    pub step: String,
    pub error: Option<String>,
    pub last_update: Option<String>,
}

pub struct Tools {
    pub dir: PathBuf,
    pub auto: bool,
    state: Mutex<InstallState>,
}

pub struct Paths {
    pub ytdlp: String,
    pub ffmpeg: String,
}

fn assets() -> (Option<&'static str>, Option<&'static str>) {
    let arm = cfg!(target_arch = "aarch64");
    if cfg!(windows) {
        (
            Some(if arm { "yt-dlp_arm64.exe" } else { "yt-dlp.exe" }),
            Some(if arm { "ffmpeg-master-latest-winarm64-gpl.zip" } else { "ffmpeg-master-latest-win64-gpl.zip" }),
        )
    } else if cfg!(target_os = "linux") {
        (
            Some(if arm { "yt-dlp_linux_aarch64" } else { "yt-dlp_linux" }),
            Some(if arm { "ffmpeg-master-latest-linuxarm64-gpl.tar.xz" } else { "ffmpeg-master-latest-linux64-gpl.tar.xz" }),
        )
    } else if cfg!(target_os = "macos") {
        // no static ffmpeg build for macOS: use Homebrew's
        (Some("yt-dlp_macos"), None)
    } else {
        (None, None)
    }
}

/// A command for a tool: a .js stand-in runs with Node; everything runs at a lower priority and, on
/// Windows, without a console window.
pub fn command(bin: &str, args: &[String]) -> Command {
    let is_js = [".js", ".cjs", ".mjs"].iter().any(|e| bin.to_ascii_lowercase().ends_with(e));
    let mut all: Vec<String> = Vec::new();
    let program = if is_js {
        all.push(bin.to_owned());
        "node".to_owned()
    } else {
        bin.to_owned()
    };
    all.extend(args.iter().cloned());
    #[cfg(unix)]
    let mut cmd = if *NICE {
        let mut c = Command::new("nice");
        c.arg("-n").arg("10").arg(&program);
        c
    } else {
        Command::new(&program)
    };
    #[cfg(not(unix))]
    let mut cmd = Command::new(&program);
    cmd.args(&all).stdin(Stdio::null()).kill_on_drop(true);
    #[cfg(windows)]
    {
        // CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    cmd
}

/// Looked up once: tools are started for every probe of every video.
#[cfg(unix)]
static NICE: std::sync::LazyLock<bool> = std::sync::LazyLock::new(|| which("nice"));

#[cfg(unix)]
fn which(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

/// stdout of a tool, trimmed; '' when it can't run, fails or takes longer than `timeout`.
pub async fn exec_text(bin: &str, args: &[&str], timeout: Duration) -> String {
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let mut cmd = command(bin, &args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::null());
    match tokio::time::timeout(timeout, cmd.output()).await {
        Ok(Ok(out)) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim().to_owned(),
        _ => String::new(),
    }
}

impl Tools {
    pub fn new(storage_dir: &Path) -> Self {
        Self {
            dir: storage_dir.join("tools"),
            auto: std::env::var("AUTO_INSTALL_TOOLS").ok().as_deref() != Some("0"),
            state: Mutex::new(InstallState::default()),
        }
    }

    fn local(&self, name: &str) -> PathBuf {
        self.dir.join(format!("{name}{EXE}"))
    }

    pub fn state(&self) -> InstallState {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn with_state(&self, f: impl FnOnce(&mut InstallState)) {
        f(&mut self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    }

    /// Which binaries to use: an explicit path → the installed copy → PATH.
    pub fn paths(&self) -> Paths {
        let pick = |env: &str, name: &str| {
            std::env::var(env).ok().filter(|s| !s.is_empty()).unwrap_or_else(|| {
                let l = self.local(name);
                if l.exists() { l.to_string_lossy().into_owned() } else { name.to_owned() }
            })
        };
        Paths { ytdlp: pick("YTDLP_PATH", "yt-dlp"), ffmpeg: pick("FFMPEG_PATH", "ffmpeg") }
    }

    async fn on_path(bin: &str, arg: &str) -> bool {
        let mut c = command(bin, &[arg.to_owned()]);
        c.stdout(Stdio::null()).stderr(Stdio::null());
        matches!(tokio::time::timeout(Duration::from_secs(15), c.status()).await, Ok(Ok(s)) if s.success())
    }

    /// Install whatever is missing (in the background at start). `force` reinstalls both. Errors are
    /// kept for Server settings.
    pub async fn ensure(&self, force: bool) {
        if self.state().installing || std::env::var("DOWNLOADS").ok().as_deref() == Some("off") {
            return;
        }
        let (yt, ff) = assets();
        let need_yt = std::env::var_os("YTDLP_PATH").is_none()
            && yt.is_some()
            && (force || (!self.local("yt-dlp").exists() && !Self::on_path("yt-dlp", "--version").await));
        let need_ff = std::env::var_os("FFMPEG_PATH").is_none()
            && ff.is_some()
            && (force || (!self.local("ffmpeg").exists() && !Self::on_path("ffmpeg", "-version").await));
        if !need_yt && !need_ff {
            return;
        }
        self.with_state(|s| {
            s.installing = true;
            s.error = None;
        });
        let r = async {
            tokio::fs::create_dir_all(&self.dir).await?;
            if need_yt {
                self.install_ytdlp(yt.unwrap_or_default()).await?;
            }
            if need_ff {
                self.install_ffmpeg(ff.unwrap_or_default()).await?;
            }
            anyhow::Ok(())
        }
        .await;
        match r {
            Ok(()) => tracing::info!("[tools] Link-download tools installed in {}", self.dir.display()),
            Err(e) => {
                tracing::warn!("[tools] Couldn’t install download tools: {e}");
                self.with_state(|s| s.error = Some(e.to_string()));
            }
        }
        self.with_state(|s| {
            s.installing = false;
            s.step.clear();
        });
    }

    async fn install_ytdlp(&self, name: &str) -> anyhow::Result<()> {
        self.with_state(|s| s.step = "Downloading yt-dlp…".into());
        let dest = self.local("yt-dlp");
        let tmp = dest.with_extension("download");
        fetch_to(&format!("{YTDLP_BASE}{name}"), &tmp).await?;
        self.with_state(|s| s.step = "Checking yt-dlp…".into());
        verify(&tmp, &format!("{YTDLP_BASE}SHA2-256SUMS"), name).await?;
        tokio::fs::rename(&tmp, &dest).await?;
        make_executable(&dest)?;
        Ok(())
    }

    async fn install_ffmpeg(&self, name: &str) -> anyhow::Result<()> {
        self.with_state(|s| s.step = "Downloading ffmpeg (about 100 MB)…".into());
        let archive = self.dir.join(name);
        let work = self.dir.join("ffmpeg-unpack");
        let r = async {
            fetch_to(&format!("{FFMPEG_BASE}{name}"), &archive).await?;
            self.with_state(|s| s.step = "Checking ffmpeg…".into());
            verify(&archive, &format!("{FFMPEG_BASE}checksums.sha256"), name).await?;
            self.with_state(|s| s.step = "Unpacking ffmpeg…".into());
            let _ = tokio::fs::remove_dir_all(&work).await;
            tokio::fs::create_dir_all(&work).await?;
            // tar reads .tar.xz on Linux and .zip on Windows 10+ (bsdtar)
            let args = vec!["-xf".to_owned(), archive.to_string_lossy().into_owned(), "-C".into(), work.to_string_lossy().into_owned()];
            let status = command("tar", &args).stdout(Stdio::null()).stderr(Stdio::null()).status().await?;
            anyhow::ensure!(status.success(), "tar exited with {status}");
            for bin in ["ffmpeg", "ffprobe"] {
                let Some(found) = find_file(&work, &format!("{bin}{EXE}")) else {
                    anyhow::ensure!(bin != "ffmpeg", "ffmpeg wasn’t found inside the download");
                    continue;
                };
                let dest = self.local(bin);
                tokio::fs::copy(&found, &dest).await?;
                make_executable(&dest)?;
            }
            anyhow::Ok(())
        }
        .await;
        let _ = tokio::fs::remove_dir_all(&work).await;
        let _ = tokio::fs::remove_file(&archive).await;
        r
    }

    /// yt-dlp breaks when sites change, so the installed copy updates itself about once a day.
    pub async fn update(&self) {
        let local = self.local("yt-dlp");
        if !local.exists() || std::env::var_os("YTDLP_PATH").is_some() || self.state().installing {
            return;
        }
        let mut c = command(&local.to_string_lossy(), &["-U".to_owned()]);
        c.stdout(Stdio::null()).stderr(Stdio::null());
        if matches!(tokio::time::timeout(Duration::from_secs(120), c.status()).await, Ok(Ok(s)) if s.success()) {
            self.with_state(|s| s.last_update = Some(crate::util::now_iso()));
        }
    }
}

fn make_executable(_p: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(_p, std::fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}

fn client() -> reqwest::Client {
    reqwest::Client::builder().user_agent("AkulavBox").build().unwrap_or_default()
}

async fn fetch_to(url: &str, dest: &Path) -> anyhow::Result<()> {
    let mut res = client().get(url).send().await?;
    let name = url.rsplit('/').next().unwrap_or(url);
    anyhow::ensure!(res.status().is_success(), "Download failed ({}) for {name}", res.status().as_u16());
    let mut out = tokio::fs::File::create(dest).await?;
    while let Some(chunk) = res.chunk().await? {
        out.write_all(&chunk).await?;
    }
    out.flush().await?;
    Ok(())
}

async fn verify(file: &Path, sums_url: &str, name: &str) -> anyhow::Result<()> {
    let res = client().get(sums_url).send().await?;
    anyhow::ensure!(res.status().is_success(), "Couldn’t get the checksum list to verify the download");
    let text = res.text().await?;
    let line = text
        .lines()
        .find(|l| l.trim().ends_with(&format!(" {name}")) || l.trim().ends_with(&format!("*{name}")))
        .ok_or_else(|| anyhow::anyhow!("No checksum published for {name}"))?;
    let want = line.split_whitespace().next().unwrap_or("").to_lowercase();
    let path = file.to_path_buf();
    let got = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        let mut h = Sha256::new();
        let mut f = std::fs::File::open(path)?;
        std::io::copy(&mut f, &mut h)?;
        Ok(hex::encode(h.finalize()))
    })
    .await??;
    anyhow::ensure!(got == want, "{name} failed its checksum check, so it wasn’t installed");
    Ok(())
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(hit) = find_file(&p, name) {
                return Some(hit);
            }
        } else if e.file_name().to_string_lossy() == name {
            return Some(p);
        }
    }
    None
}
