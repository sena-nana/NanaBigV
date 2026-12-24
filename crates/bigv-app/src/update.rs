//! 应用更新：查 GitHub 上最新的正式版本，下载安装包，核对校验值后交给它安装。
//!
//! 只有用安装包装的才能自动更新；解压即用的只提示去下载。

use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/sena-nana/NanaBigV/releases/latest";
const INSTALLER: &str = "-setup.exe";
/// 安装程序在应用旁边留下的卸载程序，据此判断是不是安装版。
const UNINSTALLER: &str = "uninstall.exe";
const MAX_BYTES: u64 = 300 << 20;
const TIMEOUT: Duration = Duration::from_secs(15);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(20 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    /// 说明和手动下载的页面。
    pub page: String,
    installer: Option<Installer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Installer {
    url: String,
    bytes: u64,
    sha256: String,
}

impl Release {
    /// 能否由应用自己下载安装。
    pub fn installable(&self) -> bool {
        self.installer.is_some() && installed()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum UpdateStatus {
    #[default]
    Unknown,
    Checking,
    Latest,
    Available(Release),
    /// 百分比。
    Downloading(u8),
    /// 安装包已核对，退出后即可安装。
    Ready(PathBuf),
    Failed(String),
}

fn installed() -> bool {
    cfg!(windows)
        && std::env::current_exe()
            .ok()
            .and_then(|exe| Some(exe.parent()?.join(UNINSTALLER).is_file()))
            .unwrap_or(false)
}

fn client(timeout: Duration) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .user_agent(concat!("NaNaBigV/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(TIMEOUT)
        .timeout(timeout)
        .build()
        .map_err(|error| format!("创建连接失败：{error}"))
}

/// 比当前新的正式版本；`None` 表示已经是最新。
pub fn check() -> Result<Option<Release>, String> {
    let response = client(TIMEOUT)?
        .get(LATEST)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|_| "连不上 GitHub".to_string())?;
    // 还没有发布过正式版本。
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(format!("GitHub 返回 {}", response.status().as_u16()));
    }
    let release: Value = response
        .json()
        .map_err(|_| "GitHub 返回了无法识别的内容".to_string())?;
    newer(&release, env!("CARGO_PKG_VERSION"))
}

fn numbers(version: &str) -> Option<[u64; 3]> {
    let mut parts = version.trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = [next()?, next()?, next()?];
    parts.next().is_none().then_some(version)
}

fn newer(release: &Value, current: &str) -> Result<Option<Release>, String> {
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let (Some(latest), Some(current)) = (numbers(tag), numbers(current)) else {
        return Err(format!("无法识别的版本号：{tag}"));
    };
    if latest <= current {
        return Ok(None);
    }
    // 没有校验值的安装包不自动安装。
    let installer = release["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|asset| {
            asset["name"]
                .as_str()
                .is_some_and(|name| name.ends_with(INSTALLER))
        })
        .find_map(|asset| {
            Some(Installer {
                url: asset["browser_download_url"].as_str()?.into(),
                bytes: asset["size"].as_u64().filter(|bytes| *bytes <= MAX_BYTES)?,
                sha256: asset["digest"].as_str()?.strip_prefix("sha256:")?.into(),
            })
        });
    Ok(Some(Release {
        version: tag.trim_start_matches('v').into(),
        page: release["html_url"].as_str().unwrap_or_default().into(),
        installer,
    }))
}

/// 下载并核对安装包。
pub fn download(release: &Release, dir: &Path, progress: impl Fn(u8)) -> Result<PathBuf, String> {
    let installer = release.installer.as_ref().ok_or("这个版本没有安装包")?;
    let disk = |error| format!("写入安装包失败：{error}");
    // 清掉以前下载的。
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir).map_err(disk)?;
    let mut response = client(DOWNLOAD_TIMEOUT)?
        .get(&installer.url)
        .send()
        .and_then(|response| response.error_for_status())
        .map_err(|_| "下载安装包失败".to_string())?;

    let part = dir.join("setup.part");
    let mut output = File::create(&part).map_err(disk)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; 256 << 10];
    let mut done = 0;
    let mut shown = 0;
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(|_| "下载中途断开".to_string())?;
        if read == 0 {
            break;
        }
        done += read as u64;
        if done > installer.bytes {
            return Err("安装包大小不对".into());
        }
        hasher.update(&buffer[..read]);
        output.write_all(&buffer[..read]).map_err(disk)?;
        let percent = (done * 100 / installer.bytes.max(1)) as u8;
        if percent != shown {
            shown = percent;
            progress(percent);
        }
    }
    drop(output);
    let sha256: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    if sha256 != installer.sha256.to_ascii_lowercase() {
        let _ = fs::remove_file(&part);
        return Err("安装包校验不通过，已删除".into());
    }
    let path = dir.join(format!("NaNaBigV-{}{INSTALLER}", release.version));
    fs::rename(part, &path).map_err(disk)?;
    Ok(path)
}

/// 在浏览器里打开发布页。
pub fn open_page(release: &Release) -> Result<(), String> {
    if !release.page.starts_with("https://github.com/") {
        return Err("发布页地址不对".into());
    }
    let opener = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(opener)
        .arg(&release.page)
        .spawn()
        .map(drop)
        .map_err(|error| format!("打不开浏览器：{error}"))
}

/// 静默安装；安装程序会等本应用退出，装好后重新打开。
pub fn install(installer: &Path) -> Result<(), String> {
    Command::new(installer)
        .args(["/S", "/RESTART"])
        .spawn()
        .map(drop)
        .map_err(|error| format!("无法启动安装程序：{error}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{BufRead, BufReader};

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag,
            "html_url": "https://example.com/release",
            "assets": [
                {"name": "nanabigv-windows-x64.zip"},
                {
                    "name": "NaNaBigV-9.0.0-setup.exe",
                    "browser_download_url": "https://example.com/setup",
                    "size": 11,
                    "digest": "sha256:b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9",
                },
            ],
        })
    }

    #[test]
    fn only_newer_versions_count() {
        for (tag, expected) in [
            ("v0.1.0", None),
            ("v0.0.9", None),
            ("v0.10.0", Some("0.10.0")),
        ] {
            let found = newer(&release(tag), "0.1.0").unwrap();
            assert_eq!(found.map(|it| it.version).as_deref(), expected);
        }
        assert!(newer(&release("nightly"), "0.1.0").is_err());
        let mut unsigned = release("v9.0.0");
        unsigned["assets"][1]["digest"] = Value::Null;
        assert_eq!(newer(&unsigned, "0.1.0").unwrap().unwrap().installer, None);
    }

    fn serve(body: &'static [u8]) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/setup", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let lines = BufReader::new(&stream).lines();
            for _ in lines
                .map_while(Result::ok)
                .take_while(|line| !line.is_empty())
            {}
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
        });
        url
    }

    #[test]
    fn a_tampered_installer_is_never_kept() {
        let dir = std::env::temp_dir().join(format!("bigv-update-{}", std::process::id()));
        for (body, good) in [(b"hello world", true), (b"hello w0rld", false)] {
            let mut found = newer(&release("v9.0.0"), "0.1.0").unwrap().unwrap();
            found.installer.as_mut().unwrap().url = serve(body);
            let result = download(&found, &dir, |_| {});
            assert_eq!(result.is_ok(), good, "{result:?}");
            let left = fs::read_dir(&dir).unwrap().count();
            assert_eq!(left, usize::from(good));
        }
        let _ = fs::remove_dir_all(dir);
    }
}
