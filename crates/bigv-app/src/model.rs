//! 应用状态：把界面消息变成引擎调用、后台任务和落盘，再把结果发布给界面。

use crate::hotkeys::Hotkeys;
use crate::navigation::{Page, Place};
use crate::screen;
use crate::ui::{BilibiliStatus, EchoStatus, Prompting, Sender, Task, Ui};
use crate::update::{self, Release, UpdateStatus};
use crate::voice::{Microphone, Report, VoiceInput};
use bigv_core::bilibili::{BilibiliConnection, BilibiliEvent, Credentials};
use bigv_core::clock::{date_time_label, duration_label, now_ms};
use bigv_core::config::{AppSettings, LiveAssistConfig};
use bigv_core::echo_live::{EchoLiveConnection, EchoLiveEvent};
use bigv_core::engine::{Job, LiveEngine, Mode, Unsaved};
use bigv_core::memory::{
    MemoryLayer, MemoryStability, MemoryStoreSnapshot, MemoryWrite, MemoryWriteStatus,
};
use bigv_core::provider::{self, ProviderConfig, ProviderJsonGenerationResult};
use bigv_core::storage::Storage;
use bigv_core::transcript::Source;
use bigv_core::vision;
use std::path::PathBuf;
use std::thread;
use std::time::Duration;

/// 编辑后停顿多久落盘。
const SAVE_DELAY_MS: u64 = 600;

type Edit<T> = Box<dyn FnOnce(&mut T) + Send>;

pub enum Msg {
    Open(Page),

    Start(Mode),
    /// 切到这份方案并开始。
    StartWithPlan(Mode, String),
    End,
    SetPaused(bool),
    TogglePaused,
    /// 手动输入的主播说的话。
    Say(String),
    /// 把这位 Agent 观众记为熟客。
    RememberAudience(String),
    /// 换一批提词。
    NextDirection,
    /// 标记或取消“本场讲过”。
    ToggleCovered(String),
    SetCompact(bool),
    HotkeysTaken(Vec<&'static str>),
    /// 分析一场练习，或失败后重试。
    Analyse(u64),

    EditConfig(Edit<LiveAssistConfig>),
    EditMemory(Edit<MemoryStoreSnapshot>),
    EditSettings(Edit<AppSettings>),
    EditProvider(Edit<ProviderConfig>),
    EditCredentials(Edit<Credentials>),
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
    JobDone {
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

    ConnectBilibili,
    DisconnectBilibili,
    Bilibili {
        connection: u64,
        event: BilibiliEvent,
    },

    /// 现在截一次屏，看模型能不能看懂。
    TryVision,
    VisionTried(Result<String, String>),

    CheckUpdate,
    UpdateChecked(Result<Option<Release>, String>),
    DownloadUpdate,
    /// 解压版自己去发布页下载。
    OpenReleasePage,
    UpdateProgress(u8),
    UpdateDownloaded(Result<PathBuf, String>),
    /// 退出并安装下载好的版本。
    InstallUpdate,

    DismissProblem,
}

/// 需要二次确认的删除。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Removal {
    Plan(String),
    Topic(String),
    Group(String),
    Memory(String),
    Practice(u64),
    VoiceModel,
}

impl Removal {
    pub fn copy(&self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Plan(_) => ("删除方案", "观众组和话题会保留，其他方案不受影响。", "删除"),
            Self::Topic(_) => ("删除话题", "所有方案都会移除这个话题。", "删除"),
            Self::Group(_) => ("删除观众组", "所有方案都会移除这个观众组。", "删除"),
            Self::Memory(_) => ("删除记忆", "之后的生成不再参考它，无法撤销。", "删除"),
            Self::Practice(_) => (
                "删除这场练习",
                "文字稿、观众反应和分析都会删除，无法撤销。",
                "删除",
            ),
            Self::VoiceModel => ("删除识别模型", "之后要重新下载才能识别主播语音。", "删除"),
        }
    }
}

pub struct Model {
    engine: LiveEngine,
    provider: ProviderConfig,
    credentials: Credentials,
    settings: AppSettings,
    storage: Storage,
    send: Sender,

    page: Page,
    compact: bool,
    removal: Option<Removal>,
    problems: Vec<String>,
    probe: Task<String>,
    models: Task<Vec<String>>,
    glance: Task<String>,
    update: UpdateStatus,
    quitting: bool,

    echo: Option<EchoLiveConnection>,
    echo_id: u64,
    echo_status: EchoStatus,
    bilibili: Option<BilibiliConnection>,
    bilibili_id: u64,
    bilibili_status: BilibiliStatus,
    voice: VoiceInput,
    hotkeys: Option<Hotkeys>,
    hotkeys_taken: Vec<&'static str>,

    unsaved: Unsaved,
    provider_unsaved: bool,
    credentials_unsaved: bool,
    settings_unsaved: bool,
    edited_at: u64,
}

impl Model {
    pub fn load(storage: Storage, send: Sender, now: u64) -> Self {
        let loaded = storage.load();
        let engine = LiveEngine::new(
            loaded.config,
            loaded.memory,
            loaded.practices,
            loaded.provider.is_ready(),
            now,
        );
        let voice = VoiceInput::new(storage.dir().join("speech"), send.clone());
        let mut model = Self {
            engine,
            provider: loaded.provider,
            credentials: loaded.bilibili,
            settings: loaded.settings,
            storage,
            send,
            page: Page::Live,
            compact: false,
            removal: None,
            problems: loaded.problems,
            probe: Task::Idle,
            models: Task::Idle,
            glance: Task::Idle,
            update: UpdateStatus::Unknown,
            quitting: false,
            echo: None,
            echo_id: 0,
            echo_status: EchoStatus::Off,
            bilibili: None,
            bilibili_id: 0,
            bilibili_status: BilibiliStatus::Off,
            voice,
            hotkeys: None,
            hotkeys_taken: vec![],
            unsaved: Unsaved::default(),
            provider_unsaved: false,
            credentials_unsaved: false,
            settings_unsaved: false,
            edited_at: 0,
        };
        model.apply_settings(now);
        if model.settings.echo_live_auto_connect {
            model.connect_echo_live();
        }
        model
    }

    pub fn settings(&self) -> &AppSettings {
        &self.settings
    }

    /// 更新已经就绪，应用应当退出。
    pub fn quitting(&self) -> bool {
        self.quitting
    }

    pub fn compact(&self) -> bool {
        self.compact
    }

    /// 是否需要定时唤醒：直播中，或有改动等待落盘。
    pub fn needs_tick(&self) -> bool {
        self.engine.session().is_some() || self.has_unsaved()
    }

    pub fn tick(&mut self, now: u64) {
        self.engine.tick(now);
        self.run_jobs();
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

            Msg::Start(mode) => self.start(mode, now),
            Msg::StartWithPlan(mode, id) => {
                self.engine
                    .update_config(|config| config.current_plan_id = id, now);
                self.start(mode, now);
            }
            Msg::End => {
                if let Some(id) = self.engine.end(now) {
                    self.page = Page::Manage(Place::Practice(Some(id)));
                }
                self.compact = false;
                self.disconnect_bilibili();
            }
            Msg::SetPaused(paused) => self.engine.set_paused(paused, now),
            Msg::TogglePaused => {
                if let Some(session) = self.engine.session() {
                    self.engine.set_paused(!session.paused, now);
                }
            }
            Msg::Say(text) => self.engine.submit_host(Source::Voice, &text, now),
            Msg::RememberAudience(name) => self.engine.remember_audience(&name, now),
            Msg::NextDirection => self.engine.next_direction(now),
            Msg::ToggleCovered(topic) => self.engine.toggle_covered(&topic, now),
            Msg::SetCompact(compact) => {
                self.compact = compact && self.engine.session().is_some();
            }
            Msg::HotkeysTaken(taken) => {
                if self.hotkeys.is_some() {
                    self.hotkeys_taken = taken;
                }
            }
            Msg::Analyse(id) => self.engine.analyse(id),

            Msg::EditConfig(edit) => self.engine.update_config(edit, now),
            Msg::EditMemory(edit) => self.engine.update_memory(edit),
            Msg::EditSettings(edit) => {
                edit(&mut self.settings);
                self.apply_settings(now);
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
            Msg::EditCredentials(edit) => {
                edit(&mut self.credentials);
                self.credentials_unsaved = true;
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
                    self.remove(removal, now);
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
            Msg::JobDone { id, result } => self.engine.finish(id, result, now),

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
                    self.engine.submit_host(Source::Voice, &text, now);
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

            Msg::ConnectBilibili => self.connect_bilibili(),
            Msg::DisconnectBilibili => self.disconnect_bilibili(),
            Msg::Bilibili { connection, event } => {
                if connection == self.bilibili_id && self.bilibili.is_some() {
                    self.bilibili_event(event, now);
                }
            }

            Msg::TryVision => {
                self.glance = Task::Running;
                let (provider, send) = (self.provider.clone(), self.send.clone());
                thread::spawn(move || {
                    let raw = look(
                        provider,
                        vision::SYSTEM,
                        vision::PROMPT,
                        Duration::from_secs(40),
                    );
                    send(Msg::VisionTried(raw.and_then(|raw| vision::parse(&raw))));
                });
            }
            Msg::VisionTried(result) => self.glance = result.into(),

            Msg::CheckUpdate => {
                if !matches!(
                    self.update,
                    UpdateStatus::Checking | UpdateStatus::Downloading(_) | UpdateStatus::Ready(_)
                ) {
                    self.update = UpdateStatus::Checking;
                    let send = self.send.clone();
                    thread::spawn(move || send(Msg::UpdateChecked(update::check())));
                }
            }
            Msg::UpdateChecked(result) => {
                self.update = match result {
                    Ok(Some(release)) => UpdateStatus::Available(release),
                    Ok(None) => UpdateStatus::Latest,
                    Err(error) => UpdateStatus::Failed(error),
                };
            }
            Msg::DownloadUpdate => self.download_update(),
            Msg::OpenReleasePage => {
                if let UpdateStatus::Available(release) = &self.update
                    && let Err(error) = update::open_page(release)
                {
                    self.update = UpdateStatus::Failed(error);
                }
            }
            Msg::UpdateProgress(percent) => {
                if let UpdateStatus::Downloading(shown) = &mut self.update {
                    *shown = percent;
                }
            }
            Msg::UpdateDownloaded(result) => {
                self.update = match result {
                    Ok(installer) => UpdateStatus::Ready(installer),
                    Err(error) => UpdateStatus::Failed(error),
                };
            }
            Msg::InstallUpdate => {
                // 进行中不打断；界面上按钮也不可用。
                if let UpdateStatus::Ready(installer) = &self.update
                    && self.engine.session().is_none()
                {
                    match update::install(installer) {
                        Ok(()) => self.quitting = true,
                        Err(error) => self.update = UpdateStatus::Failed(error),
                    }
                }
            }

            Msg::DismissProblem => {
                if !self.problems.is_empty() {
                    self.problems.remove(0);
                }
            }
        }
        self.follow_session(now);
        self.run_jobs();
        self.collect_unsaved(now);
    }

    fn start(&mut self, mode: Mode, now: u64) {
        self.engine.start(mode, now);
        self.glance = Task::Idle;
        self.page = Page::Live;
        if mode == Mode::Live && !self.bilibili_status.active() && self.credentials.is_ready() {
            self.connect_bilibili();
        }
    }

    fn download_update(&mut self) {
        let UpdateStatus::Available(release) = &self.update else {
            return;
        };
        if !release.installable() {
            return;
        }
        let (release, send) = (release.clone(), self.send.clone());
        let dir = self.storage.dir().join("update");
        self.update = UpdateStatus::Downloading(0);
        thread::spawn(move || {
            let result = update::download(&release, &dir, |percent| {
                send(Msg::UpdateProgress(percent));
            });
            send(Msg::UpdateDownloaded(result));
        });
    }

    /// 让设置立刻生效。
    fn apply_settings(&mut self, now: u64) {
        self.engine
            .set_prompter_in_practice(self.settings.prompter_in_practice, now);
        self.engine
            .set_vision(self.settings.screen_context && screen::SUPPORTED);
        if !self.settings.global_hotkeys {
            self.hotkeys = None;
            self.hotkeys_taken.clear();
        } else if self.hotkeys.is_none() {
            self.hotkeys = Hotkeys::listen(self.send.clone());
        }
    }

    /// 只在进行中且未暂停时占用麦克风。
    fn follow_session(&mut self, now: u64) {
        let running = self.engine.session().is_some_and(|session| !session.paused);
        let wanted = running && self.settings.voice_input;
        self.voice
            .follow(wanted.then_some(self.settings.microphone.as_str()));
        let speaking = self.voice.status().microphone == Microphone::Speaking;
        self.engine.set_speaking(speaking, now);
    }

    fn run_jobs(&mut self) {
        for job in self.engine.take_jobs() {
            let (provider, send) = (self.provider.clone(), self.send.clone());
            thread::spawn(move || {
                let Job {
                    id,
                    system,
                    prompt,
                    screen,
                    timeout,
                } = job;
                let result = if screen {
                    look(provider, system, &prompt, timeout)
                } else {
                    answer(provider::generate_json(provider, system, prompt, timeout))
                };
                send(Msg::JobDone { id, result });
            });
        }
    }

    fn connect_bilibili(&mut self) {
        self.bilibili_id += 1;
        let (connection, send) = (self.bilibili_id, self.send.clone());
        self.bilibili_status = BilibiliStatus::Connecting;
        self.bilibili = Some(BilibiliConnection::open(
            self.credentials.clone(),
            move |event| send(Msg::Bilibili { connection, event }),
        ));
    }

    fn disconnect_bilibili(&mut self) {
        self.bilibili = None;
        self.bilibili_status = BilibiliStatus::Off;
    }

    fn bilibili_event(&mut self, event: BilibiliEvent, now: u64) {
        match event {
            BilibiliEvent::Connected(name) => {
                self.bilibili_status = BilibiliStatus::Connected(name, 0);
            }
            BilibiliEvent::Reconnecting(reason) => {
                self.bilibili_status = BilibiliStatus::Reconnecting(reason);
            }
            BilibiliEvent::Reaction(reaction) => {
                if let BilibiliStatus::Connected(_, received) = &mut self.bilibili_status {
                    *received += 1;
                }
                self.engine.submit_reaction(reaction, now);
            }
            BilibiliEvent::Closed(reason) => {
                self.bilibili = None;
                self.bilibili_status = reason.map_or(BilibiliStatus::Off, BilibiliStatus::Failed);
            }
        }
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
                self.engine.submit_host(Source::EchoLive, &text, now);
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

    fn remove(&mut self, removal: Removal, now: u64) {
        let edit: Edit<LiveAssistConfig> = match removal {
            Removal::Plan(id) => Box::new(move |config| {
                if config.plans.len() > 1 {
                    config.plans.retain(|plan| plan.id != id);
                }
            }),
            Removal::Topic(id) => Box::new(move |config| {
                config.topic_cards.retain(|topic| topic.id != id);
            }),
            Removal::Group(id) => Box::new(move |config| {
                if config.audience_groups.len() > 1 {
                    config.audience_groups.retain(|group| group.id != id);
                }
            }),
            Removal::Memory(id) => {
                return self.engine.update_memory(|memory| memory.forget(&id));
            }
            Removal::Practice(id) => return self.engine.remove_practice(id),
            Removal::VoiceModel => {
                if let Err(error) = self.voice.remove_model() {
                    self.problems.push(format!("删除识别模型失败：{error}"));
                }
                return;
            }
        };
        self.engine.update_config(edit, now);
    }

    // ---- 落盘 ----

    fn collect_unsaved(&mut self, now: u64) {
        let changed = self.engine.take_unsaved();
        if changed != Unsaved::default() {
            self.unsaved.config |= changed.config;
            self.unsaved.practices |= changed.practices;
            self.unsaved.memory |= changed.memory;
            self.edited_at = now;
        }
    }

    fn has_unsaved(&self) -> bool {
        self.unsaved != Unsaved::default()
            || self.provider_unsaved
            || self.credentials_unsaved
            || self.settings_unsaved
    }

    /// 写入所有未保存的改动。失败会显示出来，并在下一次改动时重试。
    pub fn save(&mut self) {
        let unsaved = std::mem::take(&mut self.unsaved);
        let results = [
            unsaved
                .config
                .then(|| self.storage.save_config(self.engine.config())),
            unsaved
                .practices
                .then(|| self.storage.save_practices(self.engine.practices())),
            unsaved
                .memory
                .then(|| self.storage.save_memory(self.engine.memory())),
            std::mem::take(&mut self.provider_unsaved)
                .then(|| self.storage.save_provider(&self.provider)),
            std::mem::take(&mut self.credentials_unsaved)
                .then(|| self.storage.save_bilibili(&self.credentials)),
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

    /// 应用退出前调用：进行中则按正常流程结束本场。
    pub fn shut_down(&mut self) {
        self.engine.end(now_ms());
        self.collect_unsaved(now_ms());
        self.save();
        // 等开放平台的项目关掉，否则下次开播要等它过期。
        if let Some(connection) = self.bilibili.take() {
            connection.close();
        }
    }

    // ---- 发布 ----

    pub fn publish(&mut self, ui: &Ui, now: u64) {
        let engine = &mut self.engine;
        let session = engine.session();
        ui.page.set_if_changed(self.page.clone());
        ui.session.set_if_changed(session);
        ui.elapsed.set_if_changed(
            session.map_or_else(String::new, |_| duration_label(engine.elapsed_ms(now))),
        );
        ui.lines.set_if_changed(engine.lines().to_vec());
        ui.prompting.set_if_changed(engine.prompting().then(|| {
            let prompter = engine.prompter();
            Prompting {
                board: prompter.board.clone(),
                covered: prompter.covered.clone(),
                busy: prompter.busy(),
                error: prompter.error.clone(),
            }
        }));
        ui.audience_error
            .set_if_changed(engine.audience_error().map(String::from));
        ui.practice_blocker
            .set_if_changed(engine.practice_blocker());
        ui.model_ready.set_if_changed(self.provider.is_ready());
        ui.compact.set_if_changed(self.compact);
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
        ui.practices.set_if_changed(engine.practices().to_vec());
        ui.analyses.set_if_changed(
            engine
                .practices()
                .iter()
                .filter_map(|practice| Some((practice.id, engine.analysis_state(practice.id)?)))
                .collect(),
        );

        ui.settings.set_if_changed(self.settings.clone());
        ui.provider.set_if_changed(self.provider.clone());
        ui.probe.set_if_changed(self.probe.clone());
        ui.models.set_if_changed(self.models.clone());
        ui.glance.set_if_changed(self.glance.clone());
        let vision = self.engine.vision();
        ui.screen.set_if_changed(match vision.error() {
            Some(error) => Err(error.into()),
            None => Ok(vision.recent(now).map(String::from)),
        });
        ui.update.set_if_changed(self.update.clone());
        ui.echo.set_if_changed(self.echo_status.clone());
        ui.credentials.set_if_changed(self.credentials.clone());
        ui.bilibili.set_if_changed(self.bilibili_status.clone());
        ui.hotkeys_taken.set_if_changed(self.hotkeys_taken.clone());
        ui.voice.set_if_changed(self.voice.status().clone());
        ui.removal.set_if_changed(self.removal.clone());
        ui.problem.set_if_changed(self.problems.first().cloned());
        ui.data_dir
            .set_if_changed(self.storage.dir().display().to_string());
    }
}

/// 截一次屏并交给模型概括。
fn look(
    provider: ProviderConfig,
    system: &str,
    prompt: &str,
    timeout: Duration,
) -> Result<String, String> {
    let image = screen::capture()?;
    answer(provider::describe_image(
        provider, system, prompt, &image, timeout,
    ))
}

fn answer(result: ProviderJsonGenerationResult) -> Result<String, String> {
    match (result.content, result.error) {
        (Some(content), _) => Ok(content),
        (None, error) => Err(error.map_or_else(|| "没有返回内容".into(), |error| error.message)),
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
