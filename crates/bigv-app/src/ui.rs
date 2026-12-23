//! 界面读取的信号。只由 [`crate::model::Model::publish`] 写入；界面通过消息改变状态。

use crate::model::{Msg, Removal};
use crate::navigation::Page;
use crate::voice::{Microphone, VoiceModel, VoiceStatus};
use bigv_core::config::{AppSettings, GenerationRecord, LiveAssistConfig, default_config};
use bigv_core::engine::{Candidate, Prompter, ScreenItem, Session};
use bigv_core::memory::{MemoryStoreSnapshot, MemoryWriteRecord, empty_memory};
use bigv_core::provider::ProviderConfig;
use bigv_core::timeline::Turn;
use nana_ui::runtime::view::{Signal, signal};
use std::sync::Arc;

pub type Sender = Arc<dyn Fn(Msg) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Task<T> {
    Idle,
    Running,
    Done(T),
    Failed(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EchoStatus {
    Off,
    Connecting,
    Connected {
        received: usize,
        discarded: usize,
        last_discard: Option<String>,
    },
    Failed(String),
}

#[derive(Clone, Copy)]
pub struct Ui {
    send: Signal<Sender>,

    pub page: Signal<Page>,
    pub session: Signal<Option<Session>>,
    pub elapsed: Signal<String>,
    pub silence: Signal<u64>,
    /// 新的在后。
    pub turns: Signal<Vec<Turn>>,
    pub pending: Signal<Vec<Candidate>>,
    pub focused: Signal<Option<u64>>,
    pub rewriting: Signal<bool>,
    pub rewrite_error: Signal<Option<String>>,
    pub screen: Signal<Vec<ScreenItem>>,
    pub suggestions: Signal<Vec<Candidate>>,
    pub prompter: Signal<Option<Prompter>>,
    pub generating: Signal<bool>,
    pub model_ready: Signal<bool>,
    pub model_error: Signal<Option<String>>,
    pub rate_limited: Signal<bool>,
    pub blocked: Signal<usize>,

    pub config: Signal<LiveAssistConfig>,
    pub memory: Signal<MemoryStoreSnapshot>,
    pub quarantined: Signal<Vec<MemoryWriteRecord>>,
    pub records: Signal<Vec<GenerationRecord>>,
    pub settings: Signal<AppSettings>,
    pub provider: Signal<ProviderConfig>,
    pub probe: Signal<Task<String>>,
    pub models: Signal<Task<Vec<String>>>,
    pub echo: Signal<EchoStatus>,
    pub voice: Signal<VoiceStatus>,
    pub removal: Signal<Option<Removal>>,
    pub problem: Signal<Option<String>>,
    pub data_dir: Signal<String>,

    /// 主播语音输入框的草稿，切换页面时保留。
    pub voice_draft: Signal<String>,
}

impl Ui {
    /// 必须在视图作用域内创建。
    pub fn new(send: Sender) -> Self {
        Self {
            send: signal(send),
            page: signal(Page::Live),
            session: signal(None),
            elapsed: signal(String::new()),
            silence: signal(0),
            turns: signal(vec![]),
            pending: signal(vec![]),
            focused: signal(None),
            rewriting: signal(false),
            rewrite_error: signal(None),
            screen: signal(vec![]),
            suggestions: signal(vec![]),
            prompter: signal(None),
            generating: signal(false),
            model_ready: signal(false),
            model_error: signal(None),
            rate_limited: signal(false),
            blocked: signal(0),
            config: signal(default_config()),
            memory: signal(empty_memory()),
            quarantined: signal(vec![]),
            records: signal(vec![]),
            settings: signal(AppSettings::default()),
            provider: signal(ProviderConfig::default()),
            probe: signal(Task::Idle),
            models: signal(Task::Idle),
            echo: signal(EchoStatus::Off),
            voice: signal(VoiceStatus {
                model: VoiceModel::Missing,
                microphone: Microphone::Off,
                microphones: vec![],
            }),
            removal: signal(None),
            problem: signal(None),
            data_dir: signal(String::new()),
            voice_draft: signal(String::new()),
        }
    }

    pub fn send(&self, message: Msg) {
        self.send.with_untracked(|send| send(message));
    }

    pub fn edit_config(&self, edit: impl FnOnce(&mut LiveAssistConfig) + Send + 'static) {
        self.send(Msg::EditConfig(Box::new(edit)));
    }

    pub fn edit_memory(&self, edit: impl FnOnce(&mut MemoryStoreSnapshot) + Send + 'static) {
        self.send(Msg::EditMemory(Box::new(edit)));
    }

    pub fn edit_settings(&self, edit: impl FnOnce(&mut AppSettings) + Send + 'static) {
        self.send(Msg::EditSettings(Box::new(edit)));
    }

    pub fn edit_provider(&self, edit: impl FnOnce(&mut ProviderConfig) + Send + 'static) {
        self.send(Msg::EditProvider(Box::new(edit)));
    }
}
