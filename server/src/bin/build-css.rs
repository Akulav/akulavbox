//! Builds each app's Tailwind stylesheet: `<app>/public/tailwind.css`, from the page's
//! `<style type="text/tailwindcss">` (its theme) and the classes used in the app's sources.
//!
//!   cargo run --release --bin build-css
//!
//! Uses the standalone Tailwind CLI (one binary, no Node): `TAILWIND_CLI`, else `tailwindcss` on the
//! PATH, else `tools/tailwindcss[.exe]` at the checkout's root. The server only serves the result, so
//! run this after changing classes or the theme, and commit the stylesheets.

#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

/// The pages with Tailwind styles, and the shared folders their classes may also come from.
const PAGES: &[&str] = &["apps/trove/public", "apps/tasks/public"];
const SHARED: &[&str] = &["hub/vue"];

fn root() -> PathBuf {
    // server/ is one level below the checkout
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().map_or_else(|| PathBuf::from(".."), Path::to_path_buf)
}

fn cli(root: &Path) -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("TAILWIND_CLI") {
        return Some(PathBuf::from(p));
    }
    let exe = if cfg!(windows) { "tailwindcss.exe" } else { "tailwindcss" };
    let on_path = std::env::var_os("PATH")
        .into_iter()
        .flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>())
        .map(|d| d.join(exe))
        .find(|p| p.is_file());
    on_path.or_else(|| Some(root.join("tools").join(exe)).filter(|p| p.is_file()))
}

/// The theme block of a page, if it has one.
fn theme_of(html: &str) -> Option<&str> {
    const OPEN: &str = "<style type=\"text/tailwindcss\">";
    let start = html.find(OPEN)? + OPEN.len();
    let end = html[start..].find("</style>")? + start;
    Some(&html[start..end])
}

/// A path as CSS wants it in `@source` (forward slashes, quoted).
fn css_path(p: &Path) -> String {
    p.display().to_string().replace('\\', "/").replace('"', "\\\"")
}

fn build(cli: &Path, root: &Path, page: &str) -> Result<bool, String> {
    let dir = root.join(page);
    let html = std::fs::read_to_string(dir.join("index.html")).map_err(|e| format!("{page}/index.html: {e}"))?;
    let Some(theme) = theme_of(&html) else { return Ok(false) };
    // only the app's own files and the shared components are scanned, not the stylesheet itself
    let mut input = String::from("@import \"tailwindcss\" source(none);\n");
    for src in std::iter::once(dir.clone()).chain(SHARED.iter().map(|s| root.join(s))) {
        input.push_str(&format!("@source \"{}/**/*.{{js,html}}\";\n", css_path(&src)));
    }
    input.push_str(theme);
    let tmp = std::env::temp_dir().join(format!("akb-tailwind-{}.css", std::process::id()));
    std::fs::write(&tmp, input).map_err(|e| e.to_string())?;
    let out = dir.join("tailwind.css");
    let status = Command::new(cli).arg("-i").arg(&tmp).arg("-o").arg(&out).arg("--minify").status();
    let _ = std::fs::remove_file(&tmp);
    match status {
        Ok(s) if s.success() => Ok(true),
        Ok(s) => Err(format!("Tailwind failed for {page} ({s}).")),
        Err(e) => Err(format!("Couldn’t run {}: {e}", cli.display())),
    }
}

fn main() -> ExitCode {
    let root = root();
    let Some(cli) = cli(&root) else {
        eprintln!(
            "The Tailwind CLI wasn’t found. Download the standalone binary for this system from \
             https://github.com/tailwindlabs/tailwindcss/releases (v4), then put it on the PATH as \
             `tailwindcss`, in tools/ at the checkout's root, or set TAILWIND_CLI to its path."
        );
        return ExitCode::FAILURE;
    };
    let mut failed = false;
    for page in PAGES {
        match build(&cli, &root, page) {
            Ok(true) => println!("built {page}/tailwind.css"),
            Ok(false) => println!("{page} has no Tailwind styles"),
            Err(e) => {
                eprintln!("{e}");
                failed = true;
            }
        }
    }
    if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_theme() {
        let html = "<head><style type=\"text/tailwindcss\">@theme { --x: 1; }</style></head>";
        assert_eq!(theme_of(html), Some("@theme { --x: 1; }"));
        assert_eq!(theme_of("<style>a{}</style>"), None);
    }

    #[test]
    fn css_paths_use_forward_slashes() {
        assert_eq!(css_path(Path::new(r"C:\a\b")), "C:/a/b");
    }
}
