//! 主播语音输入：麦克风 → 断句 → 本地识别 → 文字。
//!
//! 声音只在内存里处理，不落盘，也不离开本机；联网只发生在下载识别模型时。

mod capture;
mod model;
mod recognizer;

pub use capture::microphones;
pub use model::{DOWNLOAD_BYTES, Download, Progress, installed, remove};
pub use recognizer::{Recognizer, SAMPLE_RATE, meaningful};

use capture::Capture;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::thread;
use std::time::{Duration, Instant};

/// 开着麦克风却一直收不到数据，多半是被系统权限拦下了。
const NO_AUDIO: Duration = Duration::from_secs(5);
const POLL: Duration = Duration::from_millis(200);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// 模型已载入，麦克风已打开。
    Listening,
    /// 开始或停止说话。
    Speaking(bool),
    /// 一句话的识别结果。
    Text(String),
    /// 出错并已停止。
    Failed(String),
}

/// 正在收听的麦克风；丢弃即停止并释放设备。
pub struct Listener {
    stop: Arc<AtomicBool>,
}

impl Listener {
    /// `microphone` 为空时用系统默认设备。
    pub fn start(dir: PathBuf, microphone: String, emit: impl Fn(Event) + Send + 'static) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        thread::spawn(move || {
            if let Err(error) = listen(&dir, &microphone, &stopped, &emit) {
                emit(Event::Failed(error));
            }
        });
        Self { stop }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn listen(
    dir: &std::path::Path,
    microphone: &str,
    stop: &AtomicBool,
    emit: &impl Fn(Event),
) -> Result<(), String> {
    let mut recognizer = Recognizer::load(dir)?;
    if stop.load(Ordering::Relaxed) {
        return Ok(());
    }
    let capture = Capture::open(microphone)?;
    recognizer.set_input_rate(capture.sample_rate())?;
    emit(Event::Listening);

    let mut heard_at = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        match capture.receive(POLL) {
            Ok(samples) => {
                heard_at = Instant::now();
                recognizer.feed(&samples?, emit);
            }
            Err(RecvTimeoutError::Timeout) if heard_at.elapsed() < NO_AUDIO => {}
            Err(_) => {
                return Err("麦克风没有声音数据，请检查连接和系统的麦克风权限".into());
            }
        }
    }
    Ok(())
}
