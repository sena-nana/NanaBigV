//! 主播语音输入的状态：识别模型、麦克风，以及它们的后台线程。

use crate::model::Msg;
use crate::ui::Sender;
use bigv_speech::{Download, Event, Listener, Progress};
use std::io;
use std::path::PathBuf;
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VoiceModel {
    Missing,
    /// 已收到的字节数。
    Downloading(u64),
    Unpacking,
    Ready,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Microphone {
    Off,
    Opening,
    Listening,
    Speaking,
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VoiceStatus {
    pub model: VoiceModel,
    pub microphone: Microphone,
    /// 本机可选的麦克风。
    pub microphones: Vec<String>,
}

/// 后台线程发回的消息。`run` 用来丢弃已停止的那一次。
pub enum Report {
    Download { run: u64, progress: Progress },
    Listen { run: u64, event: Event },
    Microphones(Vec<String>),
}

pub struct VoiceInput {
    dir: PathBuf,
    send: Sender,
    status: VoiceStatus,
    run: u64,
    download: Option<(u64, Download)>,
    /// 出错后仍保留，等操作者重试或停用，不自动反复打开设备。
    listener: Option<(u64, String, Listener)>,
}

impl VoiceInput {
    pub fn new(dir: PathBuf, send: Sender) -> Self {
        let mut voice = Self {
            dir,
            send,
            status: VoiceStatus {
                model: VoiceModel::Missing,
                microphone: Microphone::Off,
                microphones: vec![],
            },
            run: 0,
            download: None,
            listener: None,
        };
        voice.check_model();
        voice
    }

    pub fn status(&self) -> &VoiceStatus {
        &self.status
    }

    pub fn ready(&self) -> bool {
        self.status.model == VoiceModel::Ready
    }

    fn check_model(&mut self) {
        self.status.model = if bigv_speech::installed(&self.dir) {
            VoiceModel::Ready
        } else {
            VoiceModel::Missing
        };
    }

    pub fn download(&mut self) {
        if self.ready() || self.download.is_some() {
            return;
        }
        self.run += 1;
        let (run, send) = (self.run, self.send.clone());
        self.status.model = VoiceModel::Downloading(0);
        let download = Download::start(self.dir.clone(), move |progress| {
            send(Msg::VoiceReport(Report::Download { run, progress }));
        });
        self.download = Some((run, download));
    }

    pub fn cancel_download(&mut self) {
        self.download = None;
        self.check_model();
    }

    pub fn remove_model(&mut self) -> io::Result<()> {
        self.stop();
        let removed = bigv_speech::remove(&self.dir);
        self.check_model();
        removed
    }

    pub fn list_microphones(&self) {
        let send = self.send.clone();
        thread::spawn(move || {
            send(Msg::VoiceReport(Report::Microphones(
                bigv_speech::microphones(),
            )));
        });
    }

    /// 让收听状态与需要一致。`wanted` 是要用的麦克风，`None` 表示现在不该听。
    pub fn follow(&mut self, wanted: Option<&str>) {
        let Some(name) = wanted.filter(|_| self.ready()) else {
            self.stop();
            return;
        };
        if matches!(&self.listener, Some((_, current, _)) if current == name) {
            return;
        }
        self.run += 1;
        let (run, send) = (self.run, self.send.clone());
        self.status.microphone = Microphone::Opening;
        let listener = Listener::start(self.dir.clone(), name.to_string(), move |event| {
            send(Msg::VoiceReport(Report::Listen { run, event }));
        });
        self.listener = Some((run, name.to_string(), listener));
    }

    pub fn stop(&mut self) {
        self.listener = None;
        self.status.microphone = Microphone::Off;
    }

    /// 处理后台消息；识别出一句话时返回文字。
    pub fn report(&mut self, report: Report) -> Option<String> {
        match report {
            Report::Microphones(names) => self.status.microphones = names,
            Report::Download { run, progress } => {
                if self.download.as_ref().is_some_and(|(id, _)| *id == run) {
                    self.downloaded(progress);
                }
            }
            Report::Listen { run, event } => {
                if self.listener.as_ref().is_some_and(|(id, ..)| *id == run) {
                    return self.heard(event);
                }
            }
        }
        None
    }

    fn downloaded(&mut self, progress: Progress) {
        self.status.model = match progress {
            Progress::Received(bytes) => VoiceModel::Downloading(bytes),
            Progress::Unpacking => VoiceModel::Unpacking,
            Progress::Done => {
                self.download = None;
                VoiceModel::Ready
            }
            Progress::Failed(error) => {
                self.download = None;
                VoiceModel::Failed(error)
            }
        };
    }

    fn heard(&mut self, event: Event) -> Option<String> {
        self.status.microphone = match event {
            Event::Text(text) => return Some(text),
            Event::Listening | Event::Speaking(false) => Microphone::Listening,
            Event::Speaking(true) => Microphone::Speaking,
            Event::Failed(error) => Microphone::Failed(error),
        };
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn voice(name: &str) -> (VoiceInput, PathBuf) {
        let dir = std::env::temp_dir().join(format!("bigv-voice-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        (VoiceInput::new(dir.clone(), Arc::new(|_| {})), dir)
    }

    #[test]
    fn nothing_listens_without_a_model() {
        let (mut voice, _) = voice("missing");
        voice.follow(Some(""));
        assert_eq!(voice.status().microphone, Microphone::Off);
        assert!(voice.listener.is_none());
    }

    #[test]
    fn only_the_current_listener_is_heard() {
        let (mut voice, _) = voice("stale");
        voice.status.model = VoiceModel::Ready;
        voice.follow(Some(""));
        let first = voice.run;
        let say = |run, text: &str| Report::Listen {
            run,
            event: Event::Text(text.into()),
        };
        assert_eq!(
            voice.report(say(first, "第一句")).as_deref(),
            Some("第一句")
        );

        voice.follow(Some("另一个麦克风"));
        assert_eq!(voice.report(say(first, "迟到的话")), None);
        assert_eq!(
            voice.report(say(voice.run, "新的话")).as_deref(),
            Some("新的话")
        );

        voice.follow(None);
        assert_eq!(voice.report(say(voice.run, "停止之后")), None);
        assert_eq!(voice.status().microphone, Microphone::Off);
    }

    #[test]
    fn a_failed_microphone_waits_for_a_retry() {
        let (mut voice, _) = voice("failed");
        voice.status.model = VoiceModel::Ready;
        voice.follow(Some(""));
        let run = voice.run;
        voice.report(Report::Listen {
            run,
            event: Event::Failed("没有找到麦克风".into()),
        });
        voice.follow(Some(""));
        assert_eq!(voice.run, run, "出错后不自动重开");
        voice.stop();
        voice.follow(Some(""));
        assert_eq!(voice.status().microphone, Microphone::Opening);
    }
}
