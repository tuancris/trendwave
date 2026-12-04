use std::{
    cell::{Cell, RefCell},
    io::Read,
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
}

#[derive(Clone)]
struct Update {
    version: Version,
    url: String,
}

fn select(release: Release, current: &Version, asset: &str) -> Option<Update> {
    let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
    if release.draft || release.prerelease || !version.pre.is_empty() || &version <= current {
        return None;
    }
    release
        .assets
        .iter()
        .any(|entry| entry.name == asset && entry.state == "uploaded" && entry.size > 0)
        .then(|| Update {
            url: format!("{REPO}/releases/download/v{version}/{asset}"),
            version,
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

type CheckResult = Result<Option<Update>, ()>;

pub struct Checker {
    next: Cell<Instant>,
    result: RefCell<Option<mpsc::Receiver<CheckResult>>>,
    available: RefCell<Option<Update>>,
    manual: Cell<bool>,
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
            manual: Cell::new(false),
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

    pub fn click(&self) -> &'static str {
        if let Some(update) = self.available.borrow().as_ref() {
            return if open(&update.url) {
                tr!(
                    "Opened the download in your browser.",
                    "Đã mở link tải trong trình duyệt."
                )
            } else {
                tr!("Could not open the browser.", "Không mở được trình duyệt.")
            };
        }
        self.manual.set(true);
        self.start();
        tr!("Checking for updates…", "Đang kiểm tra cập nhật…")
    }

    pub fn poll(&self) -> Option<Notice> {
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
        self.next.set(Instant::now() + INTERVAL);
        let manual = self.manual.replace(false);
        let mut current = self.available.borrow_mut();
        let status = match result {
            Ok(Some(update)) => {
                let changed = current
                    .as_ref()
                    .is_none_or(|seen| seen.version != update.version);
                let message = (changed || manual).then(|| {
                    format!(
                        "{} {}",
                        tr!("New version available", "Có bản mới"),
                        update.version
                    )
                });
                *current = Some(update);
                message
            }
            Ok(None) => {
                *current = None;
                manual.then(|| {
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
        let label = current.as_ref().map_or_else(
            || button_label().into(),
            |update| format!("↓ {}", update.version),
        );
        Some(Notice { label, status })
    }
}

fn open(url: &str) -> bool {
    #[cfg(windows)]
    {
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
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(url)
            .spawn()
            .is_ok()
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
            update.url,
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
