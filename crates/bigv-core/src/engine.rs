//! 一场练习或直播的状态机。
//!
//! 时间由调用方提供；需要联网的工作通过 [`LiveEngine::take_jobs`] 交出去，结果由
//! [`LiveEngine::finish`] 收回，因此全部可以单测。

use crate::analysis::{self, MAX_PRACTICES, Practice};
use crate::audience::{self, Member, RoundInput};
use crate::clock::{date_time_label, duration_label, session_label};
use crate::config::LiveAssistConfig;
use crate::memory::{MemoryLayer, MemoryStability, MemoryStoreSnapshot, MemoryWrite};
use crate::prompter::{self, Prompter, Scene};
use crate::safety;
use crate::transcript::{InteractionKind, Line, Reaction, Source, Transcript};
use crate::vision::{self, Vision};
use std::collections::HashMap;
use std::time::Duration;

/// 两轮观众反应之间至少隔这么久；期间主播说的话攒到下一轮。
const ROUND_GAP_MS: u64 = 8_000;
const MAX_ROUND_GAP_MS: u64 = 60_000;
/// 两条弹幕之间至少隔这么久，读得过来。
const DELIVERY_GAP_MS: u64 = 1_200;
const MINUTE_MS: u64 = 60_000;
/// 新弹幕与最近多少行比较是否重复。
const RECENT_REACTIONS: usize = 30;
/// 主播这么长的话被照着念，算复读。
const ECHO_CHARS: usize = 8;
/// 直播的文字稿只供提词参考，不落盘。
const LIVE_LINES: usize = 400;
/// 断句要等主播停顿这么久才成立，记录说完的时间时扣掉。
const SENTENCE_PAUSE_MS: u64 = 700;
const ROUND_TIMEOUT: Duration = Duration::from_secs(40);
const ANALYSIS_TIMEOUT: Duration = Duration::from_secs(180);

/// 只借用提词需要的字段，这样 `self.prompter` 仍可以修改。
macro_rules! scene {
    ($engine:expr, $now:expr) => {
        Scene {
            elapsed_ms: $engine.elapsed_ms($now),
            silence_ms: $engine.silence_ms($now),
            screen: $engine.vision.recent($now),
            config: &$engine.config,
            host: &$engine.memory.host_profile,
            transcript: &$engine.transcript,
            speaking: $engine.speaking,
        }
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// Agent 观众。
    Practice,
    /// 真实观众。
    Live,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub mode: Mode,
    pub started_at: u64,
    pub paused: bool,
}

/// 一次模型请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    pub id: u64,
    pub system: &'static str,
    pub prompt: String,
    /// 需要附上主播当前的画面。
    pub screen: bool,
    pub timeout: Duration,
}

/// 有哪些内容需要落盘。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Unsaved {
    pub config: bool,
    pub practices: bool,
    pub memory: bool,
}

/// 某次练习的分析进展。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnalysisState {
    Running,
    Failed(String),
}

struct Round {
    job: u64,
    /// 这一轮听到哪一行。
    heard: u64,
    limit: usize,
}

struct Analysing {
    job: u64,
    truncated: bool,
}

pub struct LiveEngine {
    config: LiveAssistConfig,
    memory: MemoryStoreSnapshot,
    practices: Vec<Practice>,
    model_ready: bool,
    prompter_in_practice: bool,

    session: Option<Session>,
    paused_at: u64,
    paused_total: u64,
    transcript: Transcript,
    speaking: bool,
    /// 当前这句话从什么时候开始说。
    speech_started: Option<u64>,
    quiet_since: u64,

    cast: Vec<Member>,
    round: Option<Round>,
    round_at: Option<u64>,
    round_failures: u32,
    heard: u64,
    /// (出现时间, 反应)
    queue: Vec<(u64, Reaction)>,
    delivered: Vec<u64>,
    interest: Vec<(u64, u8)>,
    audience_error: Option<String>,

    prompter: Prompter,
    vision: Vision,
    analysing: HashMap<u64, Analysing>,
    analysis_errors: HashMap<u64, String>,

    jobs: Vec<Job>,
    last_job: u64,
    unsaved: Unsaved,
}

impl LiveEngine {
    pub fn new(
        config: LiveAssistConfig,
        memory: MemoryStoreSnapshot,
        practices: Vec<Practice>,
        model_ready: bool,
        now: u64,
    ) -> Self {
        Self {
            config,
            memory,
            practices,
            model_ready,
            prompter_in_practice: false,
            session: None,
            paused_at: 0,
            paused_total: 0,
            transcript: Transcript::default(),
            speaking: false,
            speech_started: None,
            quiet_since: now,
            cast: vec![],
            round: None,
            round_at: None,
            round_failures: 0,
            heard: 0,
            queue: vec![],
            delivered: vec![],
            interest: vec![],
            audience_error: None,
            prompter: Prompter::default(),
            vision: Vision::default(),
            analysing: HashMap::new(),
            analysis_errors: HashMap::new(),
            jobs: vec![],
            last_job: 0,
            unsaved: Unsaved::default(),
        }
    }

    // ---- 读取 ----

    pub fn config(&self) -> &LiveAssistConfig {
        &self.config
    }

    pub fn memory(&self) -> &MemoryStoreSnapshot {
        &self.memory
    }

    /// 新的在前。
    pub fn practices(&self) -> &[Practice] {
        &self.practices
    }

    pub fn session(&self) -> Option<Session> {
        self.session
    }

    pub fn lines(&self) -> &[Line] {
        self.transcript.lines()
    }

    pub fn prompter(&self) -> &Prompter {
        &self.prompter
    }

    /// 提词板现在是否在用。
    pub fn prompting(&self) -> bool {
        self.session.is_some_and(|session| match session.mode {
            Mode::Live => true,
            Mode::Practice => self.prompter_in_practice,
        })
    }

    /// 最近的画面概括，或为什么没有。
    pub fn vision(&self) -> &Vision {
        &self.vision
    }

    pub fn audience_error(&self) -> Option<&str> {
        self.audience_error.as_deref()
    }

    pub fn analysis_state(&self, practice: u64) -> Option<AnalysisState> {
        if self.analysing.contains_key(&practice) {
            return Some(AnalysisState::Running);
        }
        let error = self.analysis_errors.get(&practice)?;
        Some(AnalysisState::Failed(error.clone()))
    }

    /// 已经播了多久，不含暂停。
    pub fn elapsed_ms(&self, now: u64) -> u64 {
        self.session.map_or(0, |session| {
            let now = if session.paused { self.paused_at } else { now };
            now.saturating_sub(session.started_at + self.paused_total)
        })
    }

    pub fn silence_ms(&self, now: u64) -> u64 {
        match self.session {
            Some(session) if !session.paused && !self.speaking => {
                now.saturating_sub(self.quiet_since)
            }
            _ => 0,
        }
    }

    /// 现在为什么不能练习；`None` 表示可以。
    pub fn practice_blocker(&self) -> Option<PracticeBlocker> {
        if !self.model_ready {
            return Some(PracticeBlocker::NoModel);
        }
        let nobody = self.memory.audience_profiles.is_empty()
            && self.config.active_groups().next().is_none();
        nobody.then_some(PracticeBlocker::NoAudience)
    }

    pub fn take_unsaved(&mut self) -> Unsaved {
        std::mem::take(&mut self.unsaved)
    }

    pub fn take_jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.jobs)
    }

    // ---- 设置 ----

    pub fn update_config(&mut self, edit: impl FnOnce(&mut LiveAssistConfig), now: u64) {
        edit(&mut self.config);
        self.config.normalize();
        self.unsaved.config = true;
        self.refresh_library(now);
    }

    pub fn update_memory(&mut self, edit: impl FnOnce(&mut MemoryStoreSnapshot)) {
        edit(&mut self.memory);
        self.unsaved.memory = true;
    }

    pub fn set_model_ready(&mut self, ready: bool) {
        self.model_ready = ready;
    }

    pub fn set_prompter_in_practice(&mut self, on: bool, now: u64) {
        if self.prompter_in_practice != on {
            self.prompter_in_practice = on;
            self.prompter.cancel();
            self.refresh_library(now);
        }
    }

    pub fn set_vision(&mut self, on: bool) {
        self.vision.set_enabled(on);
    }

    // ---- 场次 ----

    /// 已经在进行时不重复开始；不满足条件的练习也不会开始。
    pub fn start(&mut self, mode: Mode, now: u64) {
        if self.session.is_some() || (mode == Mode::Practice && self.practice_blocker().is_some()) {
            return;
        }
        self.session = Some(Session {
            mode,
            started_at: now,
            paused: false,
        });
        self.paused_total = 0;
        self.transcript = match mode {
            Mode::Practice => Transcript::default(),
            Mode::Live => Transcript::with_limit(LIVE_LINES),
        };
        self.cast = match mode {
            Mode::Practice => audience::cast(&self.config, &self.memory, now),
            Mode::Live => vec![],
        };
        self.round = None;
        self.round_at = None;
        self.round_failures = 0;
        self.heard = 0;
        self.queue.clear();
        self.delivered.clear();
        self.interest.clear();
        self.audience_error = None;
        self.speaking = false;
        self.speech_started = None;
        self.quiet_since = now;
        self.prompter = Prompter::default();
        self.vision.reset();
        self.refresh_library(now);
    }

    /// 暂停后不听、不反应、不提词；进行中的请求作废。
    pub fn set_paused(&mut self, paused: bool, now: u64) {
        let Some(session) = &mut self.session else {
            return;
        };
        if session.paused == paused {
            return;
        }
        session.paused = paused;
        if paused {
            self.paused_at = now;
            self.round = None;
            self.queue.clear();
            self.prompter.cancel();
            self.vision.reset();
        } else {
            self.paused_total += now.saturating_sub(self.paused_at);
        }
        self.speaking = false;
        self.speech_started = None;
        self.quiet_since = now;
    }

    /// 结束本场。练习返回新的练习记录 id；一句话都没说时不留记录。
    pub fn end(&mut self, now: u64) -> Option<u64> {
        let duration_ms = self.elapsed_ms(now);
        let session = self.session.take()?;
        self.round = None;
        self.queue.clear();
        self.prompter.cancel();
        self.vision.reset();
        let spoke = self.lines().iter().any(|line| line.source.is_host());
        match session.mode {
            Mode::Live => {
                self.write_recap(duration_ms, now);
                None
            }
            Mode::Practice if spoke => {
                let lines = std::mem::take(&mut self.transcript).into_lines();
                self.practices.insert(
                    0,
                    Practice {
                        id: session.started_at,
                        title: self.config.current_plan().title.clone(),
                        duration_ms,
                        lines,
                        interest: std::mem::take(&mut self.interest),
                        analysis: None,
                    },
                );
                self.practices.truncate(MAX_PRACTICES);
                self.unsaved.practices = true;
                self.analyse(session.started_at);
                Some(session.started_at)
            }
            Mode::Practice => None,
        }
    }

    fn write_recap(&mut self, duration_ms: u64, now: u64) {
        let plan = self.config.current_plan();
        let covered: Vec<_> = self
            .config
            .active_topics()
            .filter(|topic| self.prompter.covered.contains(&topic.id))
            .map(|topic| topic.title.as_str())
            .collect();
        let summary = format!(
            "播了 {}{}",
            duration_label(duration_ms),
            if covered.is_empty() {
                "。".into()
            } else {
                format!("，聊过：{}。", covered.join("、"))
            }
        );
        let title = plan.title.clone();
        self.memory.write(
            MemoryWrite {
                layer: MemoryLayer::SessionRecap,
                summary,
                evidence: vec![],
                confidence: 1.0,
                stability: MemoryStability::SingleObservation,
                pollution_risks: vec![],
                audience_id: None,
                title: Some(title),
            },
            &date_time_label(now),
        );
        self.unsaved.memory = true;
    }

    // ---- 输入 ----

    /// 麦克风听到主播开口或停下。
    pub fn set_speaking(&mut self, speaking: bool, now: u64) {
        if !self.running() || self.speaking == speaking {
            return;
        }
        self.speaking = speaking;
        if speaking {
            self.speech_started = Some(now);
        }
        self.quiet_since = now;
    }

    pub fn submit_host(&mut self, source: Source, text: &str, now: u64) {
        if text.trim().is_empty() || !self.running() {
            return;
        }
        let elapsed = self.elapsed_ms(now);
        // 只有麦克风知道这句话从什么时候说起。
        let (at, until) = match self.speech_started.take() {
            Some(started) if source == Source::Voice => (
                elapsed.saturating_sub(now.saturating_sub(started)),
                elapsed.saturating_sub(if self.speaking { 0 } else { SENTENCE_PAUSE_MS }),
            ),
            _ => (elapsed, elapsed),
        };
        if self.speaking {
            self.speech_started = Some(now);
        }
        self.transcript.host(source, text, at, until);
        self.quiet_since = now;
        self.advance(now);
    }

    /// 真实直播间里的一条反应。练习时不接收。
    pub fn submit_reaction(&mut self, reaction: Reaction, now: u64) {
        if self
            .session
            .is_some_and(|session| session.mode == Mode::Live)
        {
            let at = self.elapsed_ms(now);
            self.transcript.audience(reaction, at);
            self.advance(now);
        }
    }

    pub fn tick(&mut self, now: u64) {
        self.advance(now);
    }

    fn running(&self) -> bool {
        self.session.is_some_and(|session| !session.paused)
    }

    fn advance(&mut self, now: u64) {
        let Some(session) = self.session.filter(|session| !session.paused) else {
            return;
        };
        // 只更新背景，不触发观众反应，也不触发提词。
        if self.model_ready && self.vision.due(now) {
            let job = self.request(vision::SYSTEM, vision::PROMPT.into(), ROUND_TIMEOUT);
            if let Some(job) = self.jobs.iter_mut().find(|entry| entry.id == job) {
                job.screen = true;
            }
            self.vision.asked(job, now);
        }
        if session.mode == Mode::Practice {
            self.deliver(now);
            self.react(now);
        }
        if self.prompting() {
            self.prompt(now);
        }
    }

    // ---- Agent 观众 ----

    fn deliver(&mut self, now: u64) {
        self.delivered
            .retain(|at| now.saturating_sub(*at) < MINUTE_MS);
        let rested = self
            .delivered
            .last()
            .is_none_or(|at| now.saturating_sub(*at) >= DELIVERY_GAP_MS);
        let next = self
            .queue
            .iter()
            .enumerate()
            .filter(|(_, (due, _))| *due <= now)
            .min_by_key(|(_, (due, _))| *due)
            .map(|(index, _)| index);
        if let Some(index) = next.filter(|_| rested) {
            let (_, reaction) = self.queue.remove(index);
            let at = self.elapsed_ms(now);
            self.transcript.audience(reaction, at);
            self.delivered.push(now);
        }
    }

    /// 有新内容，或主播安静得够久时，问一次观众想不想说话。
    fn react(&mut self, now: u64) {
        if self.round.is_some() || !self.model_ready || self.cast.is_empty() {
            return;
        }
        let since = self.round_at.map(|at| now.saturating_sub(at));
        let gap = (ROUND_GAP_MS << self.round_failures.min(3)).min(MAX_ROUND_GAP_MS);
        if since.is_some_and(|since| since < gap) {
            return;
        }
        let fresh = self
            .transcript
            .after(self.heard)
            .any(|line| line.source.is_host());
        let patience = u64::from(self.config.safety.silence_trigger_seconds) * 1_000;
        let silence = self.silence_ms(now);
        let bored =
            patience > 0 && silence >= patience && since.is_none_or(|since| since >= patience);
        let limit = usize::from(self.config.safety.max_generated_per_minute)
            .saturating_sub(self.delivered.len() + self.queue.len())
            .min(audience::MAX_PER_ROUND);
        if !(fresh || bored) || limit == 0 {
            return;
        }
        let prompt = audience::prompt(&RoundInput {
            config: &self.config,
            memory: &self.memory,
            cast: &self.cast,
            transcript: &self.transcript,
            heard: self.heard,
            silence_seconds: silence / 1_000,
            screen: self.vision.recent(now),
            limit,
        });
        let job = self.request(audience::SYSTEM, prompt, ROUND_TIMEOUT);
        self.round_at = Some(now);
        self.round = Some(Round {
            job,
            heard: self.transcript.last_id(),
            limit,
        });
    }

    fn finish_round(&mut self, round: Round, result: Result<String, String>, now: u64) {
        let channels = self.config.safety.channels;
        let messages = match result
            .and_then(|raw| audience::apply(&raw, &mut self.cast, channels, round.limit))
        {
            Ok(messages) => messages,
            Err(error) => {
                // 没听到的内容留到下一轮，失败越多等得越久。
                self.audience_error = Some(error);
                self.round_failures += 1;
                return;
            }
        };
        self.audience_error = None;
        self.round_failures = 0;
        self.heard = round.heard;
        self.interest
            .push((self.elapsed_ms(now), audience::average_interest(&self.cast)));
        for message in messages {
            let recent = self
                .transcript
                .lines()
                .iter()
                .rev()
                // 也不能复读主播；太短的话碰巧一样是正常的，例如互相问好。
                .filter(|line| {
                    line.source == Source::Audience || line.text.chars().count() >= ECHO_CHARS
                })
                .take(RECENT_REACTIONS)
                .map(|line| line.text.as_str())
                .chain(
                    self.queue
                        .iter()
                        .map(|(_, reaction)| reaction.text.as_str()),
                );
            // 礼物和舰长的文字固定，重复是正常的。
            let blocked = match message.reaction.kind {
                InteractionKind::Danmaku | InteractionKind::SuperChat => safety::blocked_reason(
                    &message.reaction.text,
                    &self.config,
                    &self.memory.host_profile,
                    recent,
                ),
                _ => safety::violated_rule(
                    &message.reaction.text,
                    &self.config,
                    &self.memory.host_profile,
                ),
            };
            if blocked.is_none() {
                self.queue.push((now + message.delay_ms, message.reaction));
            }
        }
    }

    /// 把本场的一位 Agent 观众记为熟客。
    pub fn remember_audience(&mut self, name: &str, now: u64) {
        if let Some(member) = self.cast.iter().find(|member| member.name == name)
            && self.memory.remember_audience(
                name,
                &format!("{}：{}", member.group_name, member.background),
                &date_time_label(now),
            )
        {
            self.unsaved.memory = true;
        }
    }

    // ---- 提词板 ----

    fn prompt(&mut self, now: u64) {
        let scene = scene!(self, now);
        self.prompter.settle(scene.speaking, now);
        if self.model_ready && self.prompter.due(&scene, now) {
            self.ask_prompter(false, now);
        }
    }

    fn ask_prompter(&mut self, manual: bool, now: u64) {
        self.last_job += 1;
        let id = self.last_job;
        let prompt = self.prompter.ask(id, &scene!(self, now), manual, now);
        self.jobs.push(Job {
            id,
            system: prompter::SYSTEM,
            prompt,
            screen: false,
            timeout: ROUND_TIMEOUT,
        });
    }

    /// 主播要求换一批。
    pub fn next_direction(&mut self, now: u64) {
        if !self.running() || !self.prompting() || self.prompter.changing() {
            return;
        }
        if self.model_ready {
            self.ask_prompter(true, now);
        } else {
            self.prompter.next_from_library(&scene!(self, now), now);
        }
    }

    pub fn toggle_covered(&mut self, topic: &str, now: u64) {
        if self.prompting() {
            self.prompter.toggle_covered(topic);
            self.refresh_library(now);
        }
    }

    /// 正在显示话题库原文时，让它跟上话题库和“讲过”的变化。
    fn refresh_library(&mut self, now: u64) {
        let empty = self.prompter.board.directions.is_empty();
        if self.prompting() && (empty || self.prompter.board.from_library) {
            self.prompter.show_library(&scene!(self, now), now);
        }
    }

    // ---- 练后分析 ----

    /// 分析一场练习；也用于失败后重试。
    pub fn analyse(&mut self, id: u64) {
        if !self.model_ready || self.analysing.contains_key(&id) {
            return;
        }
        let Some(index) = self.practices.iter().position(|practice| practice.id == id) else {
            return;
        };
        let practice = &self.practices[index];
        if !practice.worth_analysing() {
            return;
        }
        let (prompt, truncated) = analysis::prompt(practice, &self.previous_goals(index));
        let job = self.request(analysis::SYSTEM, prompt, ANALYSIS_TIMEOUT);
        self.analysis_errors.remove(&id);
        self.analysing.insert(id, Analysing { job, truncated });
    }

    /// 上一场有分析的练习里指出的改进点。
    fn previous_goals(&self, index: usize) -> Vec<String> {
        self.practices[index + 1..]
            .iter()
            .find_map(|practice| practice.analysis.as_ref())
            .map(|analysis| analysis.goals.clone())
            .unwrap_or_default()
    }

    fn finish_analysis(&mut self, id: u64, truncated: bool, result: Result<String, String>) {
        let Some(index) = self.practices.iter().position(|practice| practice.id == id) else {
            return;
        };
        let goals = self.previous_goals(index);
        let practice = &mut self.practices[index];
        match result.and_then(|raw| analysis::parse(&raw, &practice.lines, &goals, truncated)) {
            Ok(analysis) => {
                practice.analysis = Some(analysis);
                self.unsaved.practices = true;
            }
            Err(error) => {
                self.analysis_errors.insert(id, error);
            }
        }
    }

    pub fn remove_practice(&mut self, id: u64) {
        self.practices.retain(|practice| practice.id != id);
        self.analysing.remove(&id);
        self.analysis_errors.remove(&id);
        self.unsaved.practices = true;
    }

    // ---- 模型请求 ----

    fn request(&mut self, system: &'static str, prompt: String, timeout: Duration) -> u64 {
        self.last_job += 1;
        self.jobs.push(Job {
            id: self.last_job,
            system,
            prompt,
            screen: false,
            timeout,
        });
        self.last_job
    }

    /// 收回模型结果。已经作废的请求直接忽略。
    pub fn finish(&mut self, job: u64, result: Result<String, String>, now: u64) {
        if let Some(round) = self.round.take_if(|round| round.job == job) {
            self.finish_round(round, result, now);
        } else if let Some(id) = self
            .analysing
            .iter()
            .find(|(_, analysing)| analysing.job == job)
            .map(|(id, _)| *id)
        {
            if let Some(analysing) = self.analysing.remove(&id) {
                self.finish_analysis(id, analysing.truncated, result);
            }
        } else if self.vision.waits_for(job) {
            self.vision.finish(result, now);
        } else {
            let scene = scene!(self, now);
            self.prompter.finish(job, result, &scene, now);
        }
        self.advance(now);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PracticeBlocker {
    NoModel,
    NoAudience,
}

/// 场次名称，例如 `12-23 20:41 · 日常杂谈`。
pub fn practice_label(practice: &Practice) -> String {
    format!("{} · {}", session_label(practice.id), practice.title)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::memory::empty_memory;
    use crate::prompter::DirectionKind;

    const T0: u64 = 1_700_000_000_000;
    const S: u64 = 1_000;

    fn engine() -> LiveEngine {
        LiveEngine::new(default_config(), empty_memory(), vec![], true, T0)
    }

    fn practising() -> LiveEngine {
        let mut engine = engine();
        engine.start(Mode::Practice, T0);
        engine
    }

    fn say(engine: &mut LiveEngine, text: &str, now: u64) {
        engine.submit_host(Source::Voice, text, now);
    }

    fn only_job(engine: &mut LiveEngine) -> Job {
        let mut jobs = engine.take_jobs();
        assert_eq!(jobs.len(), 1, "{jobs:?}");
        jobs.remove(0)
    }

    /// 一轮反应：每条是 (观众, 内容, 延迟秒数)。
    fn round(change: i8, messages: &[(&str, &str, u64)]) -> Result<String, String> {
        let members: Vec<_> = (1..=9)
            .map(|index| serde_json::json!({"id": format!("v{index}"), "change": change, "note": "听着呢"}))
            .collect();
        let messages: Vec<_> = messages
            .iter()
            .map(|(id, text, delay)| serde_json::json!({"id": id, "text": text, "delay": delay}))
            .collect();
        Ok(serde_json::json!({"members": members, "messages": messages}).to_string())
    }

    fn heard(engine: &LiveEngine) -> Vec<&str> {
        engine
            .lines()
            .iter()
            .filter(|line| line.source == Source::Audience)
            .map(|line| line.text.as_str())
            .collect()
    }

    #[test]
    fn practice_needs_a_model_and_somebody_to_watch() {
        let mut engine = LiveEngine::new(default_config(), empty_memory(), vec![], false, T0);
        assert_eq!(engine.practice_blocker(), Some(PracticeBlocker::NoModel));
        engine.start(Mode::Practice, T0);
        assert_eq!(engine.session(), None);
        engine.start(Mode::Live, T0);
        assert!(engine.session().is_some(), "直播不依赖模型");

        let mut engine = super::tests::engine();
        engine.update_config(|config| config.plans[0].audience_group_ids.clear(), T0);
        assert_eq!(engine.practice_blocker(), Some(PracticeBlocker::NoAudience));
    }

    #[test]
    fn the_audience_reacts_to_what_was_said_at_a_readable_pace() {
        let mut engine = practising();
        say(&mut engine, "昨天我把钥匙忘在家里了", T0 + 5 * S);
        let job = only_job(&mut engine);
        assert!(job.prompt.contains("钥匙忘在家里"));

        // 等结果时说的话攒到下一轮。
        say(&mut engine, "然后我就去找了物业", T0 + 7 * S);
        assert!(engine.take_jobs().is_empty());
        let reply = round(
            20,
            &[
                ("v1", "后来呢", 0),
                ("v2", "我也干过这事", 0),
                ("v4", "昨天我把钥匙忘在家里了", 0),
                ("v3", "哈哈", 6),
            ],
        );
        engine.finish(job.id, reply, T0 + 8 * S);
        assert_eq!(heard(&engine), ["后来呢"]);
        engine.tick(T0 + 8 * S + 500);
        assert_eq!(heard(&engine).len(), 1, "两条之间留出间隔");
        engine.tick(T0 + 10 * S);
        assert_eq!(heard(&engine).len(), 2);
        engine.tick(T0 + 14 * S);
        assert_eq!(heard(&engine).len(), 3, "复读主播的那条不出现");

        let next = only_job(&mut engine);
        assert!(next.prompt.contains("找了物业") && next.prompt.contains("听着呢"));
        assert_eq!(engine.interest, [(8 * S, 70)]);
    }

    #[test]
    fn nobody_has_to_speak() {
        let mut engine = practising();
        say(&mut engine, "嗯，就是，那个，怎么说呢", T0 + 5 * S);
        let job = only_job(&mut engine);
        engine.finish(job.id, round(-20, &[]), T0 + 7 * S);
        engine.tick(T0 + 30 * S);
        assert!(heard(&engine).is_empty());
        assert!(engine.audience_error().is_none(), "沉默不是错误");
        assert!(engine.take_jobs().is_empty(), "没有新内容就不再打扰观众");
    }

    #[test]
    fn a_failure_is_shown_and_never_filled_with_made_up_danmaku() {
        let mut engine = practising();
        say(&mut engine, "听得到吗", T0 + S);
        let job = only_job(&mut engine);
        engine.finish(job.id, Err("请求超时".into()), T0 + 2 * S);
        assert_eq!(engine.audience_error(), Some("请求超时"));
        assert!(heard(&engine).is_empty());
        engine.tick(T0 + 10 * S);
        assert!(engine.take_jobs().is_empty(), "失败后等久一点");
        engine.tick(T0 + 18 * S);
        let again = only_job(&mut engine);
        assert!(
            again.prompt.contains(r#""newLines":["听得到吗"]"#),
            "没听到的内容要补听"
        );
        engine.finish(again.id, round(0, &[]), T0 + 19 * S);
        assert_eq!(engine.audience_error(), None);
    }

    #[test]
    fn silence_lets_the_audience_speak_first() {
        let mut engine = practising();
        engine.tick(T0 + 44 * S);
        assert!(engine.take_jobs().is_empty());
        engine.tick(T0 + 45 * S);
        let job = only_job(&mut engine);
        assert!(job.prompt.contains(r#""silenceSeconds":45"#));
        engine.finish(job.id, round(-20, &[]), T0 + 46 * S);
        engine.tick(T0 + 60 * S);
        assert!(engine.take_jobs().is_empty());
        engine.set_speaking(true, T0 + 80 * S);
        engine.tick(T0 + 95 * S);
        assert!(engine.take_jobs().is_empty(), "正在说话不算安静");
        engine.set_speaking(false, T0 + 96 * S);
        engine.update_config(|config| config.safety.silence_trigger_seconds = 0, T0);
        engine.tick(T0 + 900 * S);
        assert!(engine.take_jobs().is_empty(), "关掉之后一直等主播");
    }

    #[test]
    fn rules_and_the_minute_limit_still_apply() {
        let mut engine = practising();
        engine.update_config(|config| config.safety.max_generated_per_minute = 2, T0);
        say(&mut engine, "开播了", T0);
        let job = only_job(&mut engine);
        let reply = round(
            0,
            &[
                ("v1", "主播你好蠢", 0),
                ("v2", "来了来了", 0),
                ("v3", "多的一条", 0),
            ],
        );
        engine.finish(job.id, reply, T0 + S);
        assert_eq!(heard(&engine), ["来了来了"], "先按上限取两条，再去掉违规的");
        say(&mut engine, "今天聊搬家", T0 + 10 * S);
        let job = only_job(&mut engine);
        engine.finish(job.id, round(0, &[("v1", "搬哪去了", 0)]), T0 + 11 * S);
        say(&mut engine, "搬到了隔壁", T0 + 20 * S);
        assert!(engine.take_jobs().is_empty(), "这一分钟已经够了");
        engine.tick(T0 + 62 * S);
        assert_eq!(engine.take_jobs().len(), 1);
    }

    #[test]
    fn pausing_drops_the_round_and_stops_the_clock() {
        let mut engine = practising();
        say(&mut engine, "先说到这", T0 + 5 * S);
        let job = only_job(&mut engine);
        engine.set_paused(true, T0 + 6 * S);
        engine.finish(job.id, round(0, &[("v1", "迟到的弹幕", 0)]), T0 + 7 * S);
        say(&mut engine, "暂停时说的话", T0 + 8 * S);
        engine.tick(T0 + 200 * S);
        assert_eq!(engine.lines().len(), 1);
        engine.set_paused(false, T0 + 206 * S);
        assert_eq!(engine.elapsed_ms(T0 + 206 * S), 6 * S);
        engine.tick(T0 + 206 * S);
        assert!(only_job(&mut engine).prompt.contains("先说到这"));
        say(&mut engine, "继续", T0 + 208 * S);
        assert!(crate::transcript::long_pauses(engine.lines()).is_empty());
    }

    #[test]
    fn spoken_lines_remember_when_they_began() {
        let mut engine = practising();
        engine.set_speaking(true, T0 + 10 * S);
        engine.set_speaking(false, T0 + 16 * S);
        say(&mut engine, "说了大约五秒", T0 + 16 * S);
        let line = &engine.lines()[0];
        assert_eq!((line.at, line.until), (10 * S, 16 * S - SENTENCE_PAUSE_MS));
        say(&mut engine, "这句是打字", T0 + 30 * S);
        assert_eq!(engine.lines()[1].at, 30 * S);
    }

    fn story(engine: &mut LiveEngine, from: u64) {
        for (index, text) in [
            "我昨天出门的时候把钥匙忘在桌上了，走到楼下才想起来",
            "物业说开锁师傅要两个小时以后才能到，我就坐在楼梯上等",
            "结果隔壁的阿姨请我进去吃了一顿饺子，还聊了很久",
        ]
        .into_iter()
        .enumerate()
        {
            say(engine, text, from + index as u64 * 5 * S);
        }
        engine.take_jobs();
    }

    #[test]
    fn a_practice_is_kept_analysed_and_compared_with_the_last_one() {
        let mut engine = practising();
        story(&mut engine, T0 + S);
        let first = engine.end(T0 + 60 * S).unwrap();
        assert!(engine.take_unsaved().practices);
        assert_eq!(engine.practices()[0].duration_ms, 60 * S);
        assert_eq!(engine.analysis_state(first), Some(AnalysisState::Running));

        let job = only_job(&mut engine);
        engine.finish(job.id, Err("请求超时".into()), T0 + 61 * S);
        assert_eq!(
            engine.analysis_state(first),
            Some(AnalysisState::Failed("请求超时".into()))
        );
        engine.analyse(first);
        let job = only_job(&mut engine);
        let raw = r#"{"points":[{"area":"story","line":2,"quote":"我就坐在楼梯上等","comment":"这里可以加快","rewrite":"等了两小时"}],"goals":["早点说饺子"]}"#;
        engine.finish(job.id, Ok(raw.into()), T0 + 62 * S);
        assert_eq!(engine.analysis_state(first), None);
        assert_eq!(
            engine.practices()[0]
                .analysis
                .as_ref()
                .unwrap()
                .points
                .len(),
            1
        );

        engine.start(Mode::Practice, T0 + 100 * S);
        story(&mut engine, T0 + 101 * S);
        let second = engine.end(T0 + 160 * S).unwrap();
        assert!(only_job(&mut engine).prompt.contains("早点说饺子"));
        engine.remove_practice(second);
        assert_eq!(engine.practices().len(), 1);
        assert!(engine.memory().session_recaps.is_empty(), "练习不写记忆");
    }

    #[test]
    fn an_empty_practice_leaves_nothing_and_a_short_one_is_not_analysed() {
        let mut engine = practising();
        assert_eq!(engine.end(T0 + S), None);
        assert!(engine.practices().is_empty());
        engine.start(Mode::Practice, T0);
        say(&mut engine, "试音", T0 + S);
        engine.take_jobs();
        let id = engine.end(T0 + 2 * S).unwrap();
        assert!(engine.take_jobs().is_empty());
        assert_eq!(engine.analysis_state(id), None);
    }

    #[test]
    fn regulars_come_back_in_the_next_practice() {
        let mut engine = practising();
        let name = engine.cast[4].name.clone();
        engine.remember_audience(&name, T0);
        engine.remember_audience("不存在的人", T0);
        assert_eq!(engine.memory().audience_profiles.len(), 1);
        engine.end(T0);
        engine.start(Mode::Practice, T0 + S);
        assert!(engine.cast[0].remembered && engine.cast[0].name == name);
    }

    #[test]
    fn live_uses_real_danmaku_only_and_writes_one_recap() {
        let mut engine = engine();
        engine.start(Mode::Live, T0);
        assert!(
            engine.prompter().board.from_library,
            "模型回答之前先用话题库"
        );
        engine.submit_reaction(
            Reaction {
                name: "真实观众甲".into(),
                text: "主播会做饭吗".into(),
                ..Reaction::default()
            },
            T0 + 20 * S,
        );
        let job = only_job(&mut engine);
        assert_eq!(job.system, prompter::SYSTEM);
        assert!(job.prompt.contains("主播会做饭吗") && !job.prompt.contains("真实观众甲"));
        let raw = r#"{"covered":["topic-opening"],"directions":[{"type":"reply","line":1,"say":"会一点，拿手的是蛋炒饭"}]}"#;
        engine.finish(job.id, Ok(raw.into()), T0 + 21 * S);
        assert_eq!(
            engine.prompter().board.directions[0].kind,
            DirectionKind::Reply
        );
        engine.tick(T0 + 200 * S);
        assert!(
            engine
                .take_jobs()
                .iter()
                .all(|job| job.system == prompter::SYSTEM)
        );

        assert_eq!(engine.end(T0 + 3_600 * S), None);
        let recap = &engine.memory().session_recaps[0];
        assert_eq!(recap.summary, "播了 1:00:00，聊过：今天播什么。");
        assert!(engine.memory().audience_profiles.is_empty());
        assert!(engine.practices().is_empty());
    }

    #[test]
    fn the_board_is_off_in_practice_unless_asked_for() {
        let mut engine = practising();
        assert!(!engine.prompting());
        engine.next_direction(T0 + S);
        assert!(engine.take_jobs().is_empty());
        engine.set_prompter_in_practice(true, T0 + S);
        assert!(!engine.prompter().board.directions.is_empty());
        engine.next_direction(T0 + S);
        engine.next_direction(T0 + S);
        assert_eq!(engine.take_jobs().len(), 1, "连按只请求一次");
        engine.submit_reaction(Reaction::default(), T0 + 2 * S);
        assert!(engine.lines().is_empty(), "练习不混入真实弹幕");
    }

    #[test]
    fn without_a_model_the_board_walks_through_the_library() {
        let mut engine = LiveEngine::new(default_config(), empty_memory(), vec![], false, T0);
        engine.start(Mode::Live, T0);
        let first = engine.prompter().board.clone();
        engine.next_direction(T0 + S);
        assert_ne!(engine.prompter().board, first);
        assert!(engine.take_jobs().is_empty());
        for id in ["topic-opening", "topic-choice", "topic-cold"] {
            engine.toggle_covered(id, T0 + S);
        }
        assert!(engine.prompter().board.directions.is_empty());
        engine.toggle_covered("topic-cold", T0 + S);
        assert_eq!(engine.prompter().board.directions[0].about, "最近的小事");
    }

    #[test]
    fn the_screen_is_background_and_triggers_nothing() {
        let mut engine = practising();
        engine.set_vision(true);
        engine.tick(T0 + S);
        let job = only_job(&mut engine);
        assert!(job.screen, "只有看画面的请求，观众没有被触发");
        let raw = r#"{"summary":"在打 Boss"}"#.to_string();
        engine.finish(job.id, Ok(raw), T0 + 3 * S);
        assert!(engine.take_jobs().is_empty());

        say(&mut engine, "这把有点难", T0 + 5 * S);
        let round = only_job(&mut engine);
        assert!(!round.screen && round.prompt.contains("在打 Boss"));

        // 暂停后旧画面作废，进行中的请求也不再收。
        engine.set_paused(true, T0 + 6 * S);
        assert_eq!(engine.vision().recent(T0 + 6 * S), None);
        engine.tick(T0 + 200 * S);
        assert!(engine.take_jobs().is_empty());
    }
}
