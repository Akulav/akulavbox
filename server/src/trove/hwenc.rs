//! Hardware AV1 encoders. A GPU that can encode AV1 (NVIDIA RTX 40+, Intel Arc and Core Ultra, AMD
//! RX 7000+) does it many times faster than the CPU encoders and leaves the CPU free for the rest of the
//! server. ffmpeg lists an encoder whenever it was built with it, whether or not this machine has the
//! hardware, so each one is tried on a few frames before it is used; the CPU encoders stay the fallback.
//!
//! VIDEO_ENCODER picks one: auto (default), cpu (never the GPU), or an ffmpeg encoder name below.

use std::time::Duration;

const RENDER_NODE: &str = "/dev/dri/renderD128";
pub const ORDER: &[&str] = &["av1_nvenc", "av1_qsv", "av1_amf", "av1_vaapi"];

/// Constant quality, about what the CPU settings (-crf 34/35) give.
fn encoder_args(name: &str) -> &'static [&'static str] {
    match name {
        "av1_nvenc" => &["-c:v", "av1_nvenc", "-preset", "p5", "-rc", "vbr", "-cq", "35", "-b:v", "0"],
        "av1_qsv" => &["-c:v", "av1_qsv", "-preset", "medium", "-global_quality", "35"],
        "av1_amf" => &["-c:v", "av1_amf", "-quality", "balanced", "-rc", "cqp", "-qp_i", "35", "-qp_p", "35"],
        // Linux VA-API (Intel, AMD): frames are uploaded to the GPU's render node
        "av1_vaapi" => &["-vf", "format=nv12,hwupload", "-c:v", "av1_vaapi", "-rc_mode", "CQP", "-global_quality", "35"],
        _ => &[],
    }
}

fn pix_fmt(name: &str) -> Vec<String> {
    if name == "av1_vaapi" { vec![] } else { vec!["-pix_fmt".into(), "yuv420p".into()] }
}

fn input_args(name: &str) -> Vec<String> {
    if name == "av1_vaapi" { vec!["-vaapi_device".into(), RENDER_NODE.into()] } else { vec![] }
}

fn word(hay: &str, w: &str) -> bool {
    hay.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).any(|t| t == w)
}

/// The encoders `ffmpeg -encoders` lists that this machine might run, in order of preference.
pub fn listed(encoders_out: &str) -> Vec<&'static str> {
    ORDER
        .iter()
        .copied()
        .filter(|n| word(encoders_out, n))
        .filter(|n| *n != "av1_vaapi" || (cfg!(target_os = "linux") && std::path::Path::new(RENDER_NODE).exists()))
        .collect()
}

/// Encode a few frames of a test picture with `name`; true when the hardware answered.
async fn works(ffmpeg: &str, name: &str) -> bool {
    let mut args: Vec<String> = ["-hide_banner", "-loglevel", "error"].map(String::from).to_vec();
    args.extend(input_args(name));
    args.extend(["-f", "lavfi", "-i", "color=c=gray:s=320x240:r=30:d=0.2", "-frames:v", "5"].map(String::from));
    args.extend(encoder_args(name).iter().map(|s| (*s).to_owned()));
    args.extend(pix_fmt(name));
    args.extend(["-f", "null", "-"].map(String::from));
    let mut cmd = super::tools::command(ffmpeg, &args);
    cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    matches!(tokio::time::timeout(Duration::from_secs(20), cmd.status()).await, Ok(Ok(s)) if s.success())
}

/// The hardware encoder to use, or None for the CPU. Never fails: a driver that hangs or crashes only
/// means the CPU encoder is used.
pub async fn pick(ffmpeg: &str, encoders_out: &str) -> Option<&'static str> {
    let want = std::env::var("VIDEO_ENCODER").unwrap_or_else(|_| "auto".into()).trim().to_lowercase();
    if ffmpeg.is_empty() || want == "cpu" || want == "off" {
        return None;
    }
    for n in listed(encoders_out).into_iter().filter(|n| want == "auto" || *n == want) {
        if works(ffmpeg, n).await {
            return Some(n);
        }
    }
    None
}

/// ffmpeg arguments for a hardware encoder: (before -i, after).
pub fn args_for(name: &str) -> (Vec<String>, Vec<String>) {
    let mut out: Vec<String> = encoder_args(name).iter().map(|s| (*s).to_owned()).collect();
    out.extend(pix_fmt(name));
    (input_args(name), out)
}

/// A readable name for Server settings.
pub fn label(name: Option<&str>) -> Option<String> {
    let n = name?;
    Some(
        match n {
            "av1_nvenc" => "NVIDIA NVENC",
            "av1_qsv" => "Intel Quick Sync",
            "av1_amf" => "AMD AMF",
            "av1_vaapi" => "VA-API",
            "libsvtav1" => "SVT-AV1 (CPU)",
            "libaom-av1" => "libaom (CPU)",
            other => other,
        }
        .to_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_known_encoders_only() {
        let out = " V....D av1_nvenc   NVIDIA NVENC av1\n V....D av1_qsv  Intel\n V..... av1_nvencx bogus";
        assert_eq!(listed(out), vec!["av1_nvenc", "av1_qsv"]);
    }
}
