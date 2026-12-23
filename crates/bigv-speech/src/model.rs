//! 识别模型文件：下载、校验、解包。
//!
//! 每个文件先写成 `.part`，完整后才改名，因此文件存在就代表可用。

use bzip2::read::BzDecoder;
use reqwest::StatusCode;
use reqwest::blocking::Client;
use reqwest::header::RANGE;
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

pub(crate) const ASR: &str = "model.int8.onnx";
pub(crate) const TOKENS: &str = "tokens.txt";
pub(crate) const VAD: &str = "silero_vad.onnx";
const LICENSE: &str = "LICENSE";

struct Source {
    /// 依次尝试；内容由校验值保证，与来源无关。
    urls: [&'static str; 2],
    bytes: u64,
    sha256: &'static str,
}

const VAD_SOURCE: Source = Source {
    urls: [
        "https://hf-mirror.com/csukuangfj/sherpa-onnx-models/resolve/main/silero_vad.onnx",
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
    ],
    bytes: 643_854,
    sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
};

const ASR_SOURCE: Source = Source {
    urls: [
        "https://modelscope.cn/models/zhaochaoqun/sherpa-onnx-asr-models/resolve/master/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
        "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/sherpa-onnx-sense-voice-zh-en-ja-ko-yue-int8-2024-07-17.tar.bz2",
    ],
    bytes: 163_002_883,
    sha256: "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e",
};

pub const DOWNLOAD_BYTES: u64 = VAD_SOURCE.bytes + ASR_SOURCE.bytes;

/// 分块请求：中断后从已有部分继续，停滞的连接也会按块超时。
const BLOCK: u64 = 4 << 20;
const BLOCK_TIMEOUT: Duration = Duration::from_secs(90);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Progress {
    Received(u64),
    Unpacking,
    Done,
    Failed(String),
}

/// 后台下载；丢弃即取消，已下载的部分留给下次继续。
pub struct Download {
    stop: Arc<AtomicBool>,
}

impl Download {
    pub fn start(dir: PathBuf, emit: impl Fn(Progress) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || match install(&dir, &stopped, &emit) {
            Ok(true) => emit(Progress::Done),
            Ok(false) => {}
            Err(error) => emit(Progress::Failed(error)),
        });
        Self { stop }
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(crate) fn file(dir: &Path, name: &str) -> PathBuf {
    dir.join(name)
}

pub fn installed(dir: &Path) -> bool {
    [ASR, TOKENS, VAD]
        .iter()
        .all(|name| file(dir, name).is_file())
}

/// 删除模型和没下完的部分。
pub fn remove(dir: &Path) -> io::Result<()> {
    match fs::remove_dir_all(dir) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// 返回 `false` 表示中途取消。
fn install(dir: &Path, stop: &AtomicBool, emit: &impl Fn(Progress)) -> Result<bool, String> {
    fs::create_dir_all(dir).map_err(disk)?;
    let client = Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(BLOCK_TIMEOUT)
        .build()
        .map_err(|error| format!("创建下载连接失败：{error}"))?;

    let vad = file(dir, VAD);
    if !vad.is_file() {
        let part = file(dir, "silero_vad.part");
        let got = fetch(&client, &VAD_SOURCE, &part, stop, |done| {
            emit(Progress::Received(done));
        })?;
        if !got {
            return Ok(false);
        }
        fs::rename(&part, &vad).map_err(disk)?;
    }
    if !file(dir, ASR).is_file() || !file(dir, TOKENS).is_file() {
        let part = file(dir, "sense-voice.part");
        let got = fetch(&client, &ASR_SOURCE, &part, stop, |done| {
            emit(Progress::Received(VAD_SOURCE.bytes + done));
        })?;
        if !got {
            return Ok(false);
        }
        emit(Progress::Unpacking);
        unpack(File::open(&part).map_err(disk)?, dir).map_err(disk)?;
        let _ = fs::remove_file(&part);
    }
    if installed(dir) {
        Ok(true)
    } else {
        Err("模型包缺少文件".into())
    }
}

fn disk(error: io::Error) -> String {
    format!("写入模型文件失败：{error}")
}

fn fetch(
    client: &Client,
    source: &Source,
    part: &Path,
    stop: &AtomicBool,
    received: impl Fn(u64),
) -> Result<bool, String> {
    let mut last = String::new();
    for url in source.urls {
        match fetch_from(client, url, source, part, stop, &received) {
            Ok(done) => return Ok(done),
            Err(error) => last = error,
        }
    }
    Err(format!("下载失败：{last}。已下载的部分会保留，可以重试"))
}

fn fetch_from(
    client: &Client,
    url: &str,
    source: &Source,
    part: &Path,
    stop: &AtomicBool,
    received: &impl Fn(u64),
) -> Result<bool, String> {
    let mut output = OpenOptions::new()
        .create(true)
        .append(true)
        .open(part)
        .map_err(disk)?;
    let mut done = output.metadata().map_err(disk)?.len();
    received(done.min(source.bytes));
    while done < source.bytes {
        let end = (done + BLOCK).min(source.bytes);
        let response = client
            .get(url)
            .header(RANGE, format!("bytes={done}-{}", end - 1))
            .send()
            .map_err(|_| "连不上下载服务器".to_string())?;
        if response.status() != StatusCode::PARTIAL_CONTENT {
            return Err(format!("下载服务器返回 {}", response.status()));
        }
        let mut block = Vec::new();
        response
            .take(end - done)
            .read_to_end(&mut block)
            .map_err(|_| "下载中途断开".to_string())?;
        if stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        if block.is_empty() {
            return Err("下载中途断开".into());
        }
        output.write_all(&block).map_err(disk)?;
        done += block.len() as u64;
        received(done);
    }
    drop(output);
    if sha256(part).map_err(disk)? == source.sha256 {
        Ok(true)
    } else {
        // 坏数据不能留给下次续传。
        fs::remove_file(part).map_err(disk)?;
        Err("文件校验不通过".into())
    }
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut hasher = Sha256::new();
    io::copy(&mut File::open(path)?, &mut hasher)?;
    Ok(format!("{:x}", hasher.finalize()))
}

/// 只取需要的文件，按固定名字写入，忽略包里的路径。
fn unpack(archive: impl Read, dir: &Path) -> io::Result<()> {
    let mut archive = tar::Archive::new(BzDecoder::new(archive));
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let wanted = [ASR, TOKENS, LICENSE]
            .into_iter()
            .find(|name| path.file_name().is_some_and(|file| file == *name));
        if let Some(name) = wanted {
            let part = file(dir, &format!("{name}.part"));
            io::copy(&mut entry, &mut File::create(&part)?)?;
            fs::rename(part, file(dir, name))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bzip2::Compression;
    use bzip2::write::BzEncoder;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("bigv-speech-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 只支持分段请求的本机文件服务，返回它收到的起始位置。
    fn serve(content: &'static [u8], requests: usize) -> (String, thread::JoinHandle<Vec<usize>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let served = thread::spawn(move || {
            (0..requests)
                .map(|_| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut start = 0;
                    for line in BufReader::new(&stream).lines() {
                        let line = line.unwrap().to_lowercase();
                        if let Some(range) = line.strip_prefix("range: bytes=") {
                            start = range.split('-').next().unwrap().parse().unwrap();
                        }
                        if line.is_empty() {
                            break;
                        }
                    }
                    let body = &content[start..];
                    write!(
                        stream,
                        "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    )
                    .unwrap();
                    stream.write_all(body).unwrap();
                    start
                })
                .collect()
        });
        (url, served)
    }

    fn source(sha256: &'static str) -> Source {
        Source {
            urls: ["", ""],
            bytes: 11,
            sha256,
        }
    }

    fn client() -> Client {
        Client::builder().no_proxy().build().unwrap()
    }

    #[test]
    fn download_resumes_and_checks_content() {
        let dir = TempDir::new("resume");
        let part = dir.0.join("a.part");
        fs::write(&part, "hello").unwrap();
        let (url, served) = serve(b"hello world", 1);
        let source = source("b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9");
        let stop = AtomicBool::new(false);
        let done = fetch_from(&client(), &url, &source, &part, &stop, &|_| {});
        assert_eq!(done, Ok(true));
        assert_eq!(served.join().unwrap(), [5]);
        assert_eq!(fs::read(&part).unwrap(), b"hello world");
    }

    #[test]
    fn corrupt_download_is_discarded() {
        let dir = TempDir::new("corrupt");
        let part = dir.0.join("a.part");
        let (url, served) = serve(b"hello w0rld", 1);
        let stop = AtomicBool::new(false);
        let done = fetch_from(&client(), &url, &source("别的"), &part, &stop, &|_| {});
        assert!(done.is_err());
        assert!(!part.exists());
        served.join().unwrap();
    }

    #[test]
    fn unpack_takes_only_known_files() {
        let dir = TempDir::new("unpack");
        let mut builder = tar::Builder::new(BzEncoder::new(Vec::new(), Compression::fast()));
        for name in ["pkg/model.int8.onnx", "pkg/tokens.txt", "pkg/other.py"] {
            let mut header = tar::Header::new_gnu();
            header.set_size(2);
            header.set_cksum();
            builder.append_data(&mut header, name, &b"ok"[..]).unwrap();
        }
        let packed = builder.into_inner().unwrap().finish().unwrap();
        unpack(&packed[..], &dir.0).unwrap();
        assert!(!installed(&dir.0));
        fs::write(dir.0.join(VAD), "ok").unwrap();
        assert!(installed(&dir.0));
        assert!(!dir.0.join("other.py").exists());
    }
}
