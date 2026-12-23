//! 应用状态：把界面消息变成引擎调用、后台任务和落盘，再把结果发布给界面。

use crate::navigation::{Page, Place};
use crate::ui::{EchoStatus, Sender, Task, Ui};
use crate::voice::{Microphone, Report, VoiceInput};
use bigv_core::clock::{date_time_label, duration_label, now_ms};
use bigv_core::config::{AppSettings, LiveAssistConfig};
use bigv_core::demo;
use bigv_core::echo_live::{EchoLiveConnection, EchoLiveEvent};
use bigv_core::engine::{GenerationJob, LiveEngine, Unsaved};
use bigv_core::memory::{
    MemoryLayer, MemoryStability, MemoryStoreSnapshot, MemoryWrite, MemoryWriteStatus,
};
use bigv_core::planner::Rescue;
use bigv_core::provider::{self, ProviderConfig};
use bigv_core::storage::Storage;
use std::thread;

/// 编辑后停顿多久落盘。
const SAVE_DELAY_MS: u64 = 600;

type Edit<T> = Box<dyn FnOnce(&mut T) + Send>;

pub enum Msg {
    Open(Page),

    StartLive,
    StartDemo,
    EndLive,
    SetPaused(bool),
    TogglePaused,
    Voice(String),
    Rescue(Rescue),
    NextTopic,

    Focus(u64),
    FocusNext(i32),
    Adopt(u64),
    AdoptFocused,
    Ignore(u64),
    IgnoreFocused,
    BeginRewrite,
    CancelRewrite,
    Rewrite(String),
    RememberAudience(u64),

    /// 切到这份方案并开播。
    StartWithPlan(String),

    EditConfig(Edit<LiveAssistConfig>),
    EditMemory(Edit<MemoryStoreSnapshot>),
    EditSettings(Edit<AppSettings>),
    EditProvider(Edit<ProviderConfig>),
    AddFact(String),
    AddHostMemory(String),
    ResolveMemory {
        id: String,
        accept: bool,
    },
    AskRemoval(Removal),
    CancelRemoval,
    ConfirmRemoval,

    TestProvider,
    ProviderTested(Result<String, String>),
    ListModels,
    ModelsListed(Result<Vec<String>, String>),
    Generated {
        id: u64,
        result: Result<String, String>,
    },

    /// 开关麦克风；没有识别模型时去下载，出错时重试。
    ToggleVoiceInput,
    DownloadVoiceModel,
    CancelVoiceDownload,
    VoiceReport(Report),

    ConnectEchoLive,
    DisconnectEchoLive,
    EchoLive {
        connection: u64,
        event: EchoLiveEvent,
    },

    DismissProblem,
}

/// 需要二次确认的删除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    Plan(String),
    Topic(String),
    Group(String),
    Memory(String),
    Records,
    VoiceModel,
}

impl Removal {
    pub fn copy(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Plan(_) => (
                "删除方案",
                "观众组和话题卡会保留，其他方案不受影响。",
                "删除",
            ),
            Self::Topic(_) => ("删除话题卡", "所有方案都会移除这张话题卡。", "删除"),
            Self::Group(_) => ("删除观众组", "所有方案都会移除这个观众组。", "删除"),
            Self::Memory(_) => ("删除记忆", "之后的生成不再参考它，无法撤销。", "删除"),
            Self::Records => (
                "清空互动记录",
                "只清空记录，不影响长期记忆，无法撤销。",
                "清空",
            ),
            Self::VoiceModel => ("删除识别模型", "之后要重新下载才能识别主播语音。", "删除"),
        }
    }
}

pub struct Model {
    engine: LiveEngine,
    provider: ProviderConfig,
    settings: AppSettings,
    storage: Storage,
    send: Sender,

    page: Page,
    focused: Option<u64>,
    rewriting: Option<u64>,
    rewrite_error: Option<String>,
    removal: Option<Removal>,
    problems: Vec<String>,
    probe: Task<String>,
    models: Task<Vec<String>>,

    echo: Option<EchoLiveConnection>,
    echo_id: u64,
    echo_status: EchoStatus,
    voice: VoiceInput,
    /// 下一句演练台词的序号和时间。
    demo_next: Option<(usize, u64)>,

    unsaved: Unsaved,
    provider_unsaved: bool,
    settings_unsaved: bool,
    edited_at: u64,
}

impl Model {
    pub fn load(storage: Storage, send: Sender, now: u64) -> Self {
        let loaded = storage.load();
        let engine = LiveEngine::new(
            loaded.config,
            loaded.memory,
            loaded.records,
            loaded.provider.is_ready(),
            now,
        );
        let voice = VoiceInput::new(storage.dir().join("speech"), send.clone());
        let mut model = Self {
            engine,
            provider: loaded.provider,
            settings: loaded.settings,
            storage,
            send,
            page: Page::Live,
            focused: None,
            rewriting: None,
            rewrite_error: None,
            removal: None,
            problems: loaded.problems,
            probe: Task::Idle,
            models: Task::Idle,
            echo: None,
            echo_id: 0,
            echo_status: EchoStatus::Off,
            voice,
            demo_next: None,
            unsaved: Unsaved::default(),
            provider_unsaved: false,
            settings_unsaved: false,
            edited_at: 0,
        };
        if model.settings.echo_live_auto_connect {
            model.connect_echo_live();
        }
        model
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// 是否需要定时唤醒：直播中，或有改动等待落盘。
    pub fn needs_tick(&self) -> bool {
        self.engine.session().is_some() || self.has_unsaved()
    }

    pub fn tick(&mut self, now: u64) {
        let job = self.engine.tick(now);
        self.run(job);
        if let Some((index, at)) = self.demo_next
            && now >= at
            && self.engine.session().is_some_and(|session| !session.paused)
        {
            self.demo_next = demo::line(index).map(|line| {
                let job = self.engine.submit_voice(line, now);
                self.run(job);
                (index + 1, now + demo::INTERVAL_MS)
            });
        }
        self.collect_unsaved(now);
        if self.has_unsaved() && now.saturating_sub(self.edited_at) >= SAVE_DELAY_MS {
            self.save();
        }
    }

    pub fn handle(&mut self, message: Msg, now: u64) {
        match message {
            Msg::Open(page) => {
                if page == Page::Manage(Place::Voice) {
                    self.voice.list_microphones();
                }
                self.page = page;
            }

            Msg::StartLive => self.engine.start(false, now),
            Msg::StartDemo => {
                self.engine.start(true, now);
                self.demo_next = Some((0, now));
                self.page = Page::Live;
            }
            Msg::EndLive => {
                self.engine.end(now);
                self.demo_next = None;
            }
            Msg::SetPaused(paused) => self.set_paused(paused, now),
            Msg::TogglePaused => {
                if let Some(session) = self.engine.session() {
                    self.set_paused(!session.paused, now);
                }
            }
            Msg::Voice(text) => self.submit_voice(&text, now),
            Msg::Rescue(rescue) => {
                let job = self.engine.rescue(rescue, now);
                self.run(job);
            }
            Msg::NextTopic => self.engine.next_topic(now),

            Msg::Focus(id) => self.focus(Some(id)),
            Msg::FocusNext(step) => {
                let pending = self.engine.pending();
                let index = pending
                    .iter()
                    .position(|item| Some(item.id) == self.focused);
                let next = index
                    .and_then(|index| index.checked_add_signed(step as isize))
                    .and_then(|index| pending.get(index))
                    .map(|item| item.id);
                if next.is_some() {
                    self.focus(next);
                }
            }
            Msg::Adopt(id) => self.engine.adopt(id, now),
            Msg::AdoptFocused => {
                if let Some(id) = self.focused.filter(|_| self.rewriting.is_none()) {
                    self.engine.adopt(id, now);
                }
            }
            Msg::Ignore(id) => self.engine.ignore(id),
            Msg::IgnoreFocused => {
                if let Some(id) = self.focused.filter(|_| self.rewriting.is_none()) {
                    self.engine.ignore(id);
                }
            }
            Msg::BeginRewrite => self.rewriting = self.focused,
            Msg::CancelRewrite => self.focus(self.focused),
            Msg::Rewrite(text) => {
                if let Some(id) = self.rewriting {
                    self.rewrite_error = self.engine.rewrite(id, &text, now).err();
                }
            }
            Msg::RememberAudience(id) => {
                self.engine.remember_audience(id, now);
            }

            Msg::StartWithPlan(id) => {
                self.engine
                    .update_config(|config| config.current_plan_id = id);
                self.engine.start(false, now);
                self.page = Page::Live;
            }

            Msg::EditConfig(edit) => self.engine.update_config(edit),
            Msg::EditMemory(edit) => self.engine.update_memory(edit),
            Msg::EditSettings(edit) => {
                edit(&mut self.settings);
                self.settings_unsaved = true;
                self.edited_at = now;
            }
            Msg::EditProvider(edit) => {
                edit(&mut self.provider);
                self.engine.set_model_ready(self.provider.is_ready());
                self.probe = Task::Idle;
                self.provider_unsaved = true;
                self.edited_at = now;
            }
            Msg::AddFact(text) => self.confirm_memory(MemoryLayer::LongTermFact, text, now),
            Msg::AddHostMemory(text) => self.confirm_memory(MemoryLayer::HostProfile, text, now),
            Msg::ResolveMemory { id, accept } => {
                self.engine
                    .update_memory(|memory| memory.resolve_quarantined(&id, accept));
            }
            Msg::AskRemoval(removal) => self.removal = Some(removal),
            Msg::CancelRemoval => self.removal = None,
            Msg::ConfirmRemoval => {
                if let Some(removal) = self.removal.take() {
                    self.remove(removal);
                }
            }

            Msg::TestProvider => {
                self.probe = Task::Running;
                let (provider, send) = (self.provider.clone(), self.send.clone());
                thread::spawn(move || {
                    let result = provider::test_connection(provider);
                    send(Msg::ProviderTested(match result.error {
                        None => Ok(format!(
                            "连接正常，用时 {} 毫秒",
                            result.latency_ms.unwrap_or_default()
                        )),
                        Some(error) => Err(error.message),
                    }));
                });
            }
            Msg::ProviderTested(result) => self.probe = result.into(),
            Msg::ListModels => {
                self.models = Task::Running;
                let (provider, send) = (self.provider.clone(), self.send.clone());
                thread::spawn(move || {
                    let result = provider::list_models(provider);
                    send(Msg::ModelsListed(match (result.models, result.error) {
                        (Some(models), _) => Ok(models),
                        (None, error) => {
                            Err(error
                                .map_or_else(|| "没有返回模型列表".into(), |error| error.message))
                        }
                    }));
                });
            }
            Msg::ModelsListed(result) => self.models = result.into(),
            Msg::Generated { id, result } => {
                let job = self.engine.finish_generation(id, result, now);
                self.run(job);
            }

            Msg::ToggleVoiceInput => {
                if !self.voice.ready() {
                    return self.handle(Msg::Open(Page::Manage(Place::Voice)), now);
                }
                if matches!(self.voice.status().microphone, Microphone::Failed(_)) {
                    self.voice.stop();
                } else {
                    self.settings.voice_input = !self.settings.voice_input;
                    self.settings_unsaved = true;
                    self.edited_at = now;
                }
            }
            Msg::DownloadVoiceModel => self.voice.download(),
            Msg::CancelVoiceDownload => self.voice.cancel_download(),
            Msg::VoiceReport(report) => {
                if let Some(text) = self.voice.report(report) {
                    self.submit_voice(&text, now);
                }
            }

            Msg::ConnectEchoLive => self.connect_echo_live(),
            Msg::DisconnectEchoLive => {
                self.echo = None;
                self.echo_status = EchoStatus::Off;
            }
            Msg::EchoLive { connection, event } => {
                if connection == self.echo_id && self.echo.is_some() {
                    self.echo_event(event, now);
                }
            }

            Msg::DismissProblem => {
                if !self.problems.is_empty() {
                    self.problems.remove(0);
                }
            }
        }
        self.follow_session();
        self.collect_unsaved(now);
    }

    fn submit_voice(&mut self, text: &str, now: u64) {
        let job = self.engine.submit_voice(text, now);
        self.run(job);
    }

    /// 只在真实直播且未暂停时占用麦克风。
    fn follow_session(&mut self) {
        let live = self
            .engine
            .session()
            .is_some_and(|session| !session.paused && !session.demo);
        let wanted = live && self.settings.voice_input;
        self.voice
            .follow(wanted.then_some(self.settings.microphone.as_str()));
    }

    fn set_paused(&mut self, paused: bool, now: u64) {
        self.engine.set_paused(paused, now);
        if let Some((_, at)) = &mut self.demo_next {
            *at = now + demo::INTERVAL_MS;
        }
    }

    fn focus(&mut self, id: Option<u64>) {
        self.focused = id;
        self.rewriting = None;
        self.rewrite_error = None;
    }

    /// 焦点条目被处理或过期后，移到最早的一条。
    fn settle_focus(&mut self) {
        let pending = self.engine.pending();
        if !pending.iter().any(|item| Some(item.id) == self.focused) {
            self.focus(pending.first().map(|item| item.id));
        }
    }

    fn run(&self, job: Option<GenerationJob>) {
        let Some(GenerationJob { id, prompt }) = job else {
            return;
        };
        let (provider, send) = (self.provider.clone(), self.send.clone());
        thread::spawn(move || {
            let result = provider::generate_json(provider, prompt);
            let result = match (result.content, result.error) {
                (Some(content), _) => Ok(content),
                (None, error) => {
                    Err(error.map_or_else(|| "没有返回内容".into(), |error| error.message))
                }
            };
            send(Msg::Generated { id, result });
        });
    }

    fn connect_echo_live(&mut self) {
        self.echo_id += 1;
        let (connection, send) = (self.echo_id, self.send.clone());
        self.echo_status = EchoStatus::Connecting;
        self.echo = Some(EchoLiveConnection::open(
            self.settings.echo_live_url.trim().to_string(),
            move |event| send(Msg::EchoLive { connection, event }),
        ));
    }

    fn echo_event(&mut self, event: EchoLiveEvent, now: u64) {
        match event {
            EchoLiveEvent::Connected => {
                self.echo_status = EchoStatus::Connected {
                    received: 0,
                    discarded: 0,
                    last_discard: None,
                };
            }
            EchoLiveEvent::Text(text) => {
                if let EchoStatus::Connected { received, .. } = &mut self.echo_status {
                    *received += 1;
                }
                let job = self.engine.submit_echo_live(&text, now);
                self.run(job);
            }
            EchoLiveEvent::Discarded(reason) => {
                if let EchoStatus::Connected {
                    discarded,
                    last_discard,
                    ..
                } = &mut self.echo_status
                {
                    *discarded += 1;
                    *last_discard = Some(reason);
                }
            }
            EchoLiveEvent::Closed(reason) => {
                self.echo = None;
                self.echo_status = match reason {
                    Some(reason) => EchoStatus::Failed(reason),
                    None => EchoStatus::Off,
                };
            }
        }
    }

    fn confirm_memory(&mut self, layer: MemoryLayer, summary: String, now: u64) {
        let write = MemoryWrite {
            layer,
            summary,
            evidence: vec!["操作者填写".into()],
            confidence: 1.0,
            stability: MemoryStability::StreamerConfirmed,
            pollution_risks: vec![],
            audience_id: None,
            title: None,
        };
        self.engine.update_memory(|memory| {
            memory.write(write, &date_time_label(now));
        });
    }

    fn remove(&mut self, removal: Removal) {
        match removal {
            Removal::Plan(id) => self.engine.update_config(|config| {
                if config.plans.len() > 1 {
                    config.plans.retain(|plan| plan.id != id);
                }
            }),
            Removal::Topic(id) => self.engine.update_config(|config| {
                config.topic_cards.retain(|topic| topic.id != id);
            }),
            Removal::Group(id) => self.engine.update_config(|config| {
                if config.audience_groups.len() > 1 {
                    config.audience_groups.retain(|group| group.id != id);
                }
            }),
            Removal::Memory(id) => self.engine.update_memory(|memory| memory.forget(&id)),
            Removal::Records => self.engine.clear_records(),
            Removal::VoiceModel => {
                if let Err(error) = self.voice.remove_model() {
                    self.problems.push(format!("删除识别模型失败：{error}"));
                }
            }
        }
    }

    // ---- 落盘 ----

    fn collect_unsaved(&mut self, now: u64) {
        let changed = self.engine.take_unsaved();
        if changed != Unsaved::default() {
            self.unsaved.config |= changed.config;
            self.unsaved.records |= changed.records;
            self.unsaved.memory |= changed.memory;
            self.edited_at = now;
        }
    }

    fn has_unsaved(&self) -> bool {
        self.unsaved != Unsaved::default() || self.provider_unsaved || self.settings_unsaved
    }

    /// 写入所有未保存的改动。失败会显示出来，并在下一次改动时重试。
    pub fn save(&mut self) {
        let unsaved = std::mem::take(&mut self.unsaved);
        let results = [
            unsaved
                .config
                .then(|| self.storage.save_config(self.engine.config())),
            unsaved
                .records
                .then(|| self.storage.save_records(self.engine.records())),
            unsaved
                .memory
                .then(|| self.storage.save_memory(self.engine.memory())),
            std::mem::take(&mut self.provider_unsaved)
                .then(|| self.storage.save_provider(&self.provider)),
            std::mem::take(&mut self.settings_unsaved)
                .then(|| self.storage.save_settings(&self.settings)),
        ];
        for error in results.into_iter().flatten().filter_map(Result::err) {
            let problem = format!("保存失败：{error}");
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
    }

    /// 应用退出前调用：直播中则按正常流程结束本场。
    pub fn shut_down(&mut self) {
        self.engine.end(now_ms());
        self.collect_unsaved(now_ms());
        self.save();
    }

    // ---- 发布 ----

    pub fn publish(&mut self, ui: &Ui, now: u64) {
        self.settle_focus();
        let engine = &mut self.engine;
        let session = engine.session();
        ui.page.set_if_changed(self.page.clone());
        ui.session.set_if_changed(session);
        ui.elapsed
            .set_if_changed(session.map_or_else(String::new, |session| {
                duration_label(now.saturating_sub(session.started_at))
            }));
        ui.silence.set_if_changed(engine.silence_ms(now) / 1_000);
        ui.turns.set_if_changed(engine.turns().to_vec());
        ui.pending.set_if_changed(engine.pending().to_vec());
        ui.screen.set_if_changed(engine.screen().to_vec());
        ui.suggestions
            .set_if_changed(engine.suggestions().cloned().collect());
        ui.prompter.set_if_changed(engine.prompter(now));
        ui.generating.set_if_changed(engine.generating());
        ui.model_ready.set_if_changed(engine.model_ready());
        ui.model_error
            .set_if_changed(engine.model_error().map(String::from));
        ui.rate_limited.set_if_changed(engine.rate_limited());
        ui.blocked.set_if_changed(engine.blocked_count());
        ui.config.set_if_changed(engine.config().clone());
        ui.memory.set_if_changed(engine.memory().clone());
        ui.quarantined.set_if_changed(
            engine
                .memory()
                .write_records
                .iter()
                .filter(|record| record.status == MemoryWriteStatus::Quarantined)
                .cloned()
                .collect(),
        );
        ui.records.set_if_changed(engine.records().to_vec());

        ui.focused.set_if_changed(self.focused);
        ui.rewriting.set_if_changed(self.rewriting.is_some());
        ui.rewrite_error.set_if_changed(self.rewrite_error.clone());
        ui.settings.set_if_changed(self.settings.clone());
        ui.provider.set_if_changed(self.provider.clone());
        ui.probe.set_if_changed(self.probe.clone());
        ui.models.set_if_changed(self.models.clone());
        ui.echo.set_if_changed(self.echo_status.clone());
        ui.voice.set_if_changed(self.voice.status().clone());
        ui.removal.set_if_changed(self.removal.clone());
        ui.problem.set_if_changed(self.problems.first().cloned());
        ui.data_dir
            .set_if_changed(self.storage.dir().display().to_string());
    }
}

impl<T> From<Result<T, String>> for Task<T> {
    fn from(result: Result<T, String>) -> Self {
        match result {
            Ok(value) => Self::Done(value),
            Err(error) => Self::Failed(error),
        }
    }
}
