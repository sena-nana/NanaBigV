//! 界面读取的信号。只由 [`crate::model::Model::publish`] 写入；界面通过消息改变状态。

use crate::model::{Msg, Removal};
use crate::navigation::Page;
use crate::update::UpdateStatus;
use crate::voice::{Microphone, VoiceModel, VoiceStatus};
use bigv_core::analysis::Practice;
use bigv_core::bilibili::Credentials;
use bigv_core::config::{AppSettings, LiveAssistConfig, default_config};
use bigv_core::engine::{AnalysisState, PracticeBlocker, Session};
use bigv_core::memory::{MemoryStoreSnapshot, MemoryWriteRecord, empty_memory};
use bigv_core::prompter::Board;
use bigv_core::provider::ProviderConfig;
use bigv_core::transcript::Line;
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BilibiliStatus {
    Off,
    Connecting,
    /// 主播昵称和收到的条数。
    Connected(String, usize),
    Reconnecting(String),
    Failed(String),
}

impl BilibiliStatus {
    pub fn active(&self) -> bool {
        !matches!(self, Self::Off | Self::Failed(_))
    }
}

/// 提词板的显示状态。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Prompting {
    pub board: Board,
    pub covered: Vec<String>,
    pub busy: bool,
    pub error: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Ui {
    send: Signal<Sender>,

    pub page: Signal<Page>,
    pub session: Signal<Option<Session>>,
    pub elapsed: Signal<String>,
    /// 新的在后。
    pub lines: Signal<Vec<Line>>,
    /// 没有启用提词板时为空。
    pub prompting: Signal<Option<Prompting>>,
    pub audience_error: Signal<Option<String>>,
    pub practice_blocker: Signal<Option<PracticeBlocker>>,
    pub model_ready: Signal<bool>,
    /// 只显示提词板的窄窗。
    pub compact: Signal<bool>,

    pub config: Signal<LiveAssistConfig>,
    pub memory: Signal<MemoryStoreSnapshot>,
    pub quarantined: Signal<Vec<MemoryWriteRecord>>,
    /// 新的在前。
    pub practices: Signal<Vec<Practice>>,
    /// 正在分析或分析失败的练习。
    pub analyses: Signal<Vec<(u64, AnalysisState)>>,
    pub settings: Signal<AppSettings>,
    pub provider: Signal<ProviderConfig>,
    pub probe: Signal<Task<String>>,
    pub models: Signal<Task<Vec<String>>>,
    /// 手动试看一次画面的结果。
    pub glance: Signal<Task<String>>,
    /// 场次中最近一次看画面：概括，或失败原因。
    pub screen: Signal<Result<Option<String>, String>>,
    pub update: Signal<UpdateStatus>,
    pub echo: Signal<EchoStatus>,
    pub credentials: Signal<Credentials>,
    pub bilibili: Signal<BilibiliStatus>,
    /// 被其他程序占用、没有注册上的全局快捷键。
    pub hotkeys_taken: Signal<Vec<&'static str>>,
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
            lines: signal(vec![]),
            prompting: signal(None),
            audience_error: signal(None),
            practice_blocker: signal(None),
            model_ready: signal(false),
            compact: signal(false),
            config: signal(default_config()),
            memory: signal(empty_memory()),
            quarantined: signal(vec![]),
            practices: signal(vec![]),
            analyses: signal(vec![]),
            settings: signal(AppSettings::default()),
            provider: signal(ProviderConfig::default()),
            probe: signal(Task::Idle),
            models: signal(Task::Idle),
            glance: signal(Task::Idle),
            screen: signal(Ok(None)),
            update: signal(UpdateStatus::Unknown),
            echo: signal(EchoStatus::Off),
            credentials: signal(Credentials::default()),
            bilibili: signal(BilibiliStatus::Off),
            hotkeys_taken: signal(vec![]),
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

    pub fn edit_credentials(&self, edit: impl FnOnce(&mut Credentials) + Send + 'static) {
        self.send(Msg::EditCredentials(Box::new(edit)));
    }

    pub fn edit_provider(&self, edit: impl FnOnce(&mut ProviderConfig) + Send + 'static) {
        self.send(Msg::EditProvider(Box::new(edit)));
    }
}
