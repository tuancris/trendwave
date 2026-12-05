use std::{
    cell::{Cell, RefCell},
    io::Read,
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use reqwest::{blocking::Client, StatusCode};
use semver::Version;
use serde::Deserialize;

use crate::language::tr;

const REPO: &str = "https://github.com/tuancris/trendwave";
const API: &str = "https://api.github.com/repos/tuancris/trendwave/releases/latest";
const INTERVAL: Duration = Duration::from_secs(30 * 60);
const RETRY_INTERVAL: Duration = Duration::from_secs(2 * 60);
const MAX_RESPONSE: u64 = 256 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    state: String,
    size: u64,
    #[cfg(target_os = "macos")]
    digest: Option<String>,
}

#[derive(Clone)]
struct Update {
    version: Version,
    target: String,
    #[cfg(target_os = "macos")]
    sha256: Option<String>,
}

fn select(release: Release, current: &Version, asset: &str) -> Option<Update> {
    let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    if release.draft || release.prerelease || !version.pre.is_empty() || &version <= current {
        return None;
    }
    release
        .assets
        .iter()
        .find(|entry| entry.name == asset && entry.state == "uploaded" && entry.size > 0)
        .map(|_entry| Update {
            target: format!("{REPO}/releases/download/v{version}/{asset}"),
            version,
            #[cfg(target_os = "macos")]
            sha256: _entry
                .digest
                .as_deref()
                .and_then(|digest| digest.strip_prefix("sha256:"))
                .and_then(valid_sha256),
        })
}

fn asset_name() -> &'static str {
    #[cfg(windows)]
    {
        let installed = std::env::current_exe()
            .ok()
            .and_then(|path| {
                let parent = path.parent()?;
                Some(std::fs::read_dir(parent).ok()?.flatten().any(|entry| {
                    let name = entry.file_name();
                    name.to_str()
                        .is_some_and(|name| name.starts_with("unins") && name.ends_with(".exe"))
                }))
            })
            .unwrap_or(false);
        if installed {
            "trend-wave-windows-x64-setup.exe"
        } else {
            "trend-wave-windows-x64.exe"
        }
    }
    #[cfg(target_os = "macos")]
    {
        "trend-wave-macos-universal.dmg"
    }
}

fn fetch() -> Result<Option<Update>, Box<dyn std::error::Error>> {
    let response = Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("TrendWave/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .send()?;
    if response.status() == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut body = Vec::new();
    response
        .error_for_status()?
        .take(MAX_RESPONSE + 1)
        .read_to_end(&mut body)?;
    if body.len() as u64 > MAX_RESPONSE {
        return Err("release response too large".into());
    }
    let release = serde_json::from_slice(&body)?;
    Ok(select(
        release,
        &Version::parse(env!("CARGO_PKG_VERSION"))?,
        asset_name(),
    ))
}

#[derive(Deserialize)]
struct LocalRelease {
    version: String,
    path: PathBuf,
    #[cfg(target_os = "macos")]
    sha256: Option<String>,
}

#[cfg(target_os = "macos")]
fn valid_sha256(value: &str) -> Option<String> {
    (value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| value.to_ascii_lowercase())
}

fn local_release() -> Option<Update> {
    let support = crate::language::settings_dir()?;
    let file = std::fs::File::open(support.join("local-update.json")).ok()?;
    let mut bytes = Vec::new();
    file.take(8193).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 8192 {
        return None;
    }
    let release: LocalRelease = serde_json::from_slice(&bytes).ok()?;
    let current = Version::parse(env!("CARGO_PKG_VERSION")).ok()?;
    let version = Version::parse(&release.version).ok()?;
    if version <= current || !version.pre.is_empty() {
        return None;
    }
    // Legacy manifests pointed into Documents. Reject them before touching the path.
    #[cfg(target_os = "macos")]
    if release.path
        != support
            .join("Updates")
            .join(version.to_string())
            .join(asset_name())
    {
        return None;
    }
    if !release.path.is_absolute()
        || release.path.file_name()?.to_str()? != asset_name()
        || !release.path.is_file()
    {
        return None;
    }
    Some(Update {
        version,
        target: release.path.to_str()?.to_owned(),
        #[cfg(target_os = "macos")]
        sha256: Some(valid_sha256(release.sha256.as_deref()?)?),
    })
}

type CheckResult = Result<Option<Update>, ()>;

pub struct Checker {
    next: Cell<Instant>,
    result: RefCell<Option<mpsc::Receiver<CheckResult>>>,
    available: RefCell<Option<Update>>,
    local_next: Cell<Instant>,
    local: RefCell<Option<Update>>,
    manual: Cell<bool>,
    #[cfg(target_os = "macos")]
    installer: RefCell<Option<std::process::Child>>,
}

pub struct Notice {
    pub label: String,
    pub status: Option<String>,
}

pub fn button_label() -> &'static str {
    tr!("Updates", "Cập nhật")
}

impl Checker {
    pub fn new() -> Self {
        Self {
            next: Cell::new(Instant::now()),
            result: RefCell::new(None),
            available: RefCell::new(None),
            local_next: Cell::new(Instant::now()),
            local: RefCell::new(None),
            manual: Cell::new(false),
            #[cfg(target_os = "macos")]
            installer: RefCell::new(None),
        }
    }

    fn start(&self) {
        if self.result.borrow().is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        *self.result.borrow_mut() = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(fetch().map_err(|_| ()));
        });
    }

    fn best(&self) -> Option<Update> {
        let local = self.local.borrow();
        let remote = self.available.borrow();
        match (local.as_ref(), remote.as_ref()) {
            (Some(local), Some(remote)) if remote.version >= local.version => Some(remote.clone()),
            (Some(local), _) => Some(local.clone()),
            (None, remote) => remote.cloned(),
        }
    }

    pub fn click(&self) -> &'static str {
        *self.local.borrow_mut() = local_release();
        if let Some(update) = self.best() {
            #[cfg(target_os = "macos")]
            {
                if self.installer.borrow().is_some() {
                    return tr!("Installing update…", "Đang cài bản cập nhật…");
                }
                if let Some(installer) = install_update(&update) {
                    self.installer.replace(Some(installer));
                    return tr!(
                        "Preparing and installing update…",
                        "Đang chuẩn bị và cài bản cập nhật…"
                    );
                }
                return tr!(
                    "Automatic installation is unavailable. Install the DMG from Releases.",
                    "Chưa thể tự cài. Hãy dùng bộ cài DMG trên GitHub Releases."
                );
            }
            #[cfg(windows)]
            {
                let remote = update.target.starts_with("https://");
                return if open(&update.target) {
                    if remote {
                        tr!(
                            "Opened the download in your browser.",
                            "Đã mở link tải trong trình duyệt."
                        )
                    } else {
                        tr!("Opened the local installer.", "Đã mở bộ cài trên máy.")
                    }
                } else {
                    tr!("Could not open the installer.", "Không mở được bộ cài.")
                };
            }
        }
        self.manual.set(true);
        self.start();
        tr!("Checking for updates…", "Đang kiểm tra cập nhật…")
    }

    pub fn poll(&self) -> Option<Notice> {
        #[cfg(target_os = "macos")]
        {
            let failed = self
                .installer
                .borrow_mut()
                .as_mut()
                .is_some_and(|child| !matches!(child.try_wait(), Ok(None)));
            if failed {
                self.installer.take();
                let update = self.best()?;
                return Some(Notice {
                    label: format!("↓ {}", update.version),
                    status: Some(
                        tr!(
                            "Update failed. Your current version is still available.",
                            "Cài cập nhật thất bại. Bạn vẫn có thể dùng bản hiện tại."
                        )
                        .into(),
                    ),
                });
            }
        }
        let before = self.best().map(|update| update.version);
        if Instant::now() >= self.local_next.get() {
            self.local_next.set(Instant::now() + Duration::from_secs(5));
            *self.local.borrow_mut() = local_release();
        }
        let remote_status = self.poll_remote();
        let best = self.best();
        let after = best.as_ref().map(|update| &update.version);
        if before.as_ref() == after && remote_status.is_none() {
            return None;
        }
        let status = if before.as_ref() != after {
            best.as_ref().map(|update| {
                format!(
                    "{} {}",
                    tr!("New version available", "Có bản mới"),
                    update.version
                )
            })
        } else {
            remote_status.flatten()
        };
        let label = best.map_or_else(
            || button_label().into(),
            |update| format!("↓ {}", update.version),
        );
        Some(Notice { label, status })
    }

    fn poll_remote(&self) -> Option<Option<String>> {
        let pending = self.result.borrow().as_ref().map(mpsc::Receiver::try_recv);
        let result = match pending {
            Some(Ok(result)) => result,
            Some(Err(mpsc::TryRecvError::Disconnected)) => Err(()),
            Some(Err(mpsc::TryRecvError::Empty)) => return None,
            None => {
                if Instant::now() >= self.next.get() {
                    self.start();
                }
                return None;
            }
        };
        self.result.borrow_mut().take();
        let interval = if result.is_err() {
            RETRY_INTERVAL
        } else {
            INTERVAL
        };
        self.next.set(Instant::now() + interval);
        let manual = self.manual.replace(false);
        let mut current = self.available.borrow_mut();
        let status = match result {
            Ok(Some(update)) => {
                *current = Some(update);
                None
            }
            Ok(None) => {
                *current = None;
                (manual && self.local.borrow().is_none()).then(|| {
                    tr!(
                        "No newer release is available.",
                        "Chưa có bản phát hành mới."
                    )
                    .into()
                })
            }
            Err(()) => manual.then(|| {
                tr!(
                    "Could not check GitHub for updates.",
                    "Không kiểm tra được cập nhật từ GitHub."
                )
                .into()
            }),
        };
        Some(status)
    }
}

#[cfg(target_os = "macos")]
fn install_update(update: &Update) -> Option<std::process::Child> {
    let executable = std::env::current_exe().ok()?;
    let app = executable.parent()?.parent()?.parent()?;
    let applications = PathBuf::from(std::env::var_os("HOME")?).join("Applications");
    if app.file_name()?.to_str()? != "Trend Wave.app"
        || (app.parent()? != std::path::Path::new("/Applications") && app.parent()? != applications)
    {
        return None;
    }
    std::process::Command::new("/bin/bash")
        .arg("-c")
        .arg(include_str!("../packaging/install-local-update.sh"))
        .arg("trend-wave-updater")
        .arg(&update.target)
        .arg(update.sha256.as_ref()?)
        .arg(update.version.to_string())
        .arg(app)
        .arg(std::process::id().to_string())
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()
}

#[cfg(windows)]
fn open(url: &str) -> bool {
    use std::ptr::null_mut;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            std::ptr::null(),
            url.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        ) as usize
            > 32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_offers_a_newer_stable_release_with_the_right_uploaded_asset() {
        let fixture = r#"{"tag_name":"v0.2.10","draft":false,"prerelease":false,"assets":[{"name":"trend-wave-windows-x64-setup.exe","state":"uploaded","size":42,"browser_download_url":"https://example.org/untrusted"}]}"#;
        let asset = "trend-wave-windows-x64-setup.exe";
        let current = Version::parse("0.2.9").unwrap();
        let update = select(serde_json::from_str(fixture).unwrap(), &current, asset).unwrap();
        assert_eq!(
            update.target,
            format!("{REPO}/releases/download/v0.2.10/{asset}")
        );
        for invalid in [
            fixture.replace("0.2.10", "0.2.8"),
            fixture.replace("0.2.10", "0.3.0-beta.1"),
            fixture.replace("\"draft\":false", "\"draft\":true"),
            fixture.replace("uploaded", "new"),
        ] {
            assert!(select(serde_json::from_str(&invalid).unwrap(), &current, asset).is_none());
        }
        assert!(select(
            serde_json::from_str(fixture).unwrap(),
            &current,
            "trend-wave-macos-universal.dmg"
        )
        .is_none());
    }
}
