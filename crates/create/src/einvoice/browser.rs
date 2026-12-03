//! The page to PDF through an installed Chromium-based browser (Edge, Chrome, Chromium), run
//! headless as a separate process, the way Office documents go through LibreOffice: each run gets
//! its own temporary folder and a fresh browser profile with JavaScript blocked, every web address
//! sent to a proxy that isn't there and every host name unresolvable, and a time limit. The page
//! itself already has no scripts and loads nothing ([`super::html`]); the browser settings are the
//! second line.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use crate::CreateError;
use crate::office::native::{Run, WorkDir, file_url, run_limited};

/// The longest a page may take to print.
pub const TIMEOUT: Duration = Duration::from_secs(90);

/// The largest PDF read back.
const MAX_PDF: u64 = 256 * 1024 * 1024;

/// The browser's switches, beside the profile folder, the output file and the page. Each was
/// checked one by one with Edge 158.0.4370.45 and Chrome 158.0.8127.89 on Windows (2026-12-02):
/// with all of them the page prints. `--blink-settings=scriptEnabled=false` is left out: with it
/// headless Edge exits without writing the PDF; `--disable-javascript` is left out too: scripts
/// still ran. JavaScript is turned off by the profile instead ([`PROFILE_PREFERENCES`]).
pub(crate) const SWITCHES: [&str; 16] = [
    "--headless",
    "--disable-gpu",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    "--disable-default-apps",
    "--disable-background-networking",
    "--disable-component-update",
    "--no-pings",
    // Every request goes to a proxy on a closed port, the loopback address too, and no host name
    // resolves: nothing the page names can be fetched (the einvoice tests check that a local
    // listener the page names gets no connection).
    "--proxy-server=http://127.0.0.1:9",
    "--proxy-bypass-list=<-loopback>",
    "--host-resolver-rules=MAP * ~NOTFOUND",
    // No date, title or address printed in the margins (the switch's current and older name).
    "--no-pdf-header-footer",
    "--print-to-pdf-no-header",
    "--disable-features=Translate,MediaRouter,OptimizationHints,AutofillServerCommunication",
];

/// The fresh profile's settings (`Default/Preferences`): JavaScript blocked for every page. With
/// it a page whose script writes 3,000 lines printed to one page (22 KB) instead of 828 KB, in Edge
/// and Chrome alike; the einvoice tests check it again.
pub(crate) const PROFILE_PREFERENCES: &str = r#"{"profile":{"default_content_setting_values":{"javascript":2}}}"#;

/// The program names browsers install on the `PATH`.
#[cfg(windows)]
const PATH_NAMES: &[&str] = &["msedge.exe", "chrome.exe"];
#[cfg(not(windows))]
const PATH_NAMES: &[&str] = &["microsoft-edge", "microsoft-edge-stable", "google-chrome", "google-chrome-stable", "chromium", "chromium-browser"];

/// The usual install locations: Edge first, then Chrome, then Chromium.
#[cfg(windows)]
fn default_locations(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let bases: Vec<PathBuf> =
        ["ProgramFiles(x86)", "ProgramFiles", "ProgramW6432", "LOCALAPPDATA"].iter().filter_map(|k| env(k)).map(PathBuf::from).collect();
    let mut out = Vec::new();
    for app in [
        ["Microsoft", "Edge", "Application", "msedge.exe"],
        ["Google", "Chrome", "Application", "chrome.exe"],
        ["Chromium", "Application", "chrome.exe", ""],
    ] {
        for base in &bases {
            let mut p = base.clone();
            for part in app.iter().filter(|p| !p.is_empty()) {
                p.push(part);
            }
            out.push(p);
        }
    }
    out
}

#[cfg(target_os = "macos")]
fn default_locations(env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let apps = [
        "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        "Chromium.app/Contents/MacOS/Chromium",
    ];
    let mut out: Vec<PathBuf> = apps.iter().map(|a| PathBuf::from("/Applications").join(a)).collect();
    if let Some(home) = env("HOME") {
        out.extend(apps.iter().map(|a| PathBuf::from(&home).join("Applications").join(a)));
    }
    out
}

#[cfg(not(any(windows, target_os = "macos")))]
fn default_locations(_env: &dyn Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    [
        "/usr/bin/microsoft-edge",
        "/usr/bin/microsoft-edge-stable",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/opt/microsoft/msedge/msedge",
        "/opt/google/chrome/chrome",
        "/snap/bin/chromium",
    ]
    .iter()
    .map(PathBuf::from)
    .collect()
}

/// Where to look, in order: `MIGEZ_BROWSER`, the install folders, then each `PATH` folder.
fn candidates(override_path: Option<OsString>, path: Option<OsString>, defaults: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = override_path.filter(|p| !p.is_empty()).map(PathBuf::from).into_iter().collect();
    out.extend(defaults);
    if let Some(path) = path {
        for dir in std::env::split_paths(&path) {
            out.extend(PATH_NAMES.iter().map(|name| dir.join(name)));
        }
    }
    out
}

/// The browser that prints e-invoices, if one is installed.
pub fn browser() -> Option<PathBuf> {
    let defaults = default_locations(&|key| std::env::var_os(key));
    candidates(std::env::var_os("MIGEZ_BROWSER"), std::env::var_os("PATH"), defaults).into_iter().find(|p| p.is_file())
}

/// Print `html` to PDF with the browser at `program`.
pub fn print(program: &std::path::Path, html: &str, timeout: Duration) -> Result<Vec<u8>, CreateError> {
    let failed = |why: String| CreateError::Invalid(why);
    let work = WorkDir::new().map_err(|e| failed(format!("couldn't make a temporary folder: {e}")))?;
    let page = work.0.join("page.html");
    let profile = work.0.join("profile");
    let out_dir = work.0.join("out");
    let pdf = out_dir.join("page.pdf");
    std::fs::write(&page, html)
        .and_then(|()| std::fs::create_dir_all(profile.join("Default")))
        .and_then(|()| std::fs::write(profile.join("Default").join("Preferences"), PROFILE_PREFERENCES))
        .and_then(|()| std::fs::create_dir(&out_dir))
        .map_err(|e| failed(format!("couldn't prepare the conversion: {e}")))?;
    let mut command = Command::new(program);
    command
        .args(SWITCHES)
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg(format!("--print-to-pdf={}", pdf.display()))
        .arg(file_url(&page))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console window flashes up.
        command.creation_flags(0x0800_0000);
    }
    let name = program.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match run_limited(command, timeout, Some((&out_dir, MAX_PDF))) {
        Ok(Run::Exited(_)) => {}
        Ok(Run::TooLarge) => return Err(failed(format!("the PDF grew past {} MB; {name} was stopped", MAX_PDF >> 20))),
        Ok(Run::TimedOut) => return Err(failed(format!("{name} took longer than {} seconds and was stopped", timeout.as_secs()))),
        Err(e) => return Err(failed(format!("couldn't start {name}: {e}"))),
    }
    let bytes = std::fs::read(&pdf).map_err(|_| failed(format!("{name} didn't make a PDF")))?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(failed(format!("{name}'s output isn't a PDF")));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_override_comes_first_then_install_folders_then_the_path() {
        let c = candidates(Some("X:/my/browser".into()), Some(std::env::join_paths(["A:/bin"]).unwrap()), vec![PathBuf::from("Y:/edge")]);
        assert_eq!(c.first(), Some(&PathBuf::from("X:/my/browser")));
        assert_eq!(c.get(1), Some(&PathBuf::from("Y:/edge")));
        assert!(c.iter().skip(2).all(|p| p.starts_with("A:/bin")));
        assert_eq!(candidates(Some("".into()), None, Vec::new()), Vec::<PathBuf>::new());
    }

    #[cfg(windows)]
    #[test]
    fn windows_looks_for_edge_before_chrome() {
        let env = |k: &str| (k == "ProgramFiles(x86)").then(|| OsString::from(r"C:\PF86"));
        let d = default_locations(&env);
        assert_eq!(d.first(), Some(&PathBuf::from(r"C:\PF86\Microsoft\Edge\Application\msedge.exe")));
        assert_eq!(d.get(1), Some(&PathBuf::from(r"C:\PF86\Google\Chrome\Application\chrome.exe")));
    }
}
