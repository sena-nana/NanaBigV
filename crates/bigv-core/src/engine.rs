//! 直播状态机。所有时间由调用方传入；需要联网的生成以 [`GenerationJob`] 交出，
//! 结果再通过 [`LiveEngine::finish_generation`] 送回。

use crate::clock::{date_time_label, duration_label};
use crate::config::{
    GenerationRecord, LiveAssistConfig, MAX_GENERATION_RECORDS, OutputMode, RecordStatus,
    TopicCard, TopicStage,
};
use crate::context::{ContextEventInput, ContextSourceKind, ContextWindowState};
use crate::local;
use crate::memory::{MemoryLayer, MemoryStability, MemoryStoreSnapshot, MemoryWrite};
use crate::planner::{
    Intent, InteractionKind, Plan, PlanInput, Planner, Reaction, Rescue, Rhythm, Trigger,
    infer_rhythm, topic_stage,
};
use crate::prompt::{self, Generated, PromptInput};
use crate::rng::Rng;
use crate::safety;
use crate::timeline::{Timeline, Turn, TurnKind};
use std::collections::{HashMap, VecDeque};

const MAX_PENDING: usize = 8;
const MAX_SCREEN: usize = 80;
const MAX_SUGGESTIONS: usize = 5;
/// 候选放太久就接不上话了。
const PENDING_TTL_MS: u64 = 120_000;
const ROUND_GAP_MS: u64 = 4_000;
const DELIVERY_GAP_MS: u64 = 2_500;
/// 有主播语音时，Echo-Live 只补充上下文，不单独触发。
const VOICE_PRIORITY_MS: u64 = 60_000;
const GENERATION_TIMEOUT_MS: u64 = 40_000;
const RATE_WINDOW_MS: u64 = 60_000;
/// 熟客在一场里上屏达到这个条数，才整理成画像候选。
const PROFILE_OBSERVATIONS: usize = 3;
/// 画像候选里引用几句原话，每句最多多少字。
const PROFILE_QUOTES: usize = 3;
const PROFILE_QUOTE_CHARS: usize = 40;
/// 记住本场多少条被人工忽略的内容，避免再次生成。
const MAX_DISMISSED: usize = 30;

#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub id: u64,
    pub kind: InteractionKind,
    pub audience_id: String,
    pub audience_name: String,
    pub group_name: String,
    pub reaction: Reaction,
    pub style: String,
    pub remembered: bool,
    pub content: String,
    pub amount: Option<String>,
    pub trigger: String,
    /// 所属话轮，见 [`crate::timeline`]。
    pub turn: u64,
    /// 正在回应的那句话；冷场和手动救场为空。
    pub quote: String,
    pub tags: Vec<String>,
    pub similarity: u8,
    pub created_at: u64,
    /// 由本地模板生成，而不是模型。
    pub local: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ScreenItem {
    pub id: u64,
    pub turn: u64,
    pub kind: InteractionKind,
    pub audience_name: String,
    pub content: String,
    pub amount: Option<String>,
    pub shown_at: u64,
    /// 可以“记为熟客”时的风格描述；已是熟客或演练时为 `None`。
    pub memorable: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GenerationJob {
    pub id: u64,
    pub prompt: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    pub started_at: u64,
    pub demo: bool,
    pub paused: bool,
}

/// 主播提词。
#[derive(Debug, Clone, PartialEq)]
pub struct Prompter {
    pub stage: TopicStage,
    pub title: String,
    pub talking_point: String,
    pub avoid: Vec<String>,
    /// 除当前以外还能换几张。
    pub others: usize,
}

/// 哪些数据变了、需要由调用方落盘。
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Unsaved {
    pub config: bool,
    pub records: bool,
    pub memory: bool,
}

#[derive(Default)]
struct Tally {
    voice: usize,
    delivered: usize,
    rewritten: usize,
    ignored: usize,
    blocked: usize,
    topics: Vec<String>,
    /// 熟客 id → 本场上屏的话，新的在后。
    regulars: HashMap<String, Vec<String>>,
}

struct Round {
    id: u64,
    started_at: u64,
    trigger: Trigger,
    /// 正在回应的话轮；救场为 `None`，产出内容时再开新的话轮。
    turn: Option<u64>,
    quote: String,
    topic_id: Option<String>,
    intents: Vec<Intent>,
}

pub struct LiveEngine {
    config: LiveAssistConfig,
    memory: MemoryStoreSnapshot,
    records: Vec<GenerationRecord>,
    /// 模型配置齐全；否则直接用本地模板。
    model_ready: bool,

    session: Option<Session>,
    context: ContextWindowState,
    timeline: Timeline,
    planner: Planner,
    tally: Tally,
    pending: Vec<Candidate>,
    outbox: VecDeque<Candidate>,
    suggestions: VecDeque<Candidate>,
    screen: Vec<ScreenItem>,
    /// 本场被人工忽略的内容，新的在前。
    dismissed: VecDeque<String>,

    round: Option<Round>,
    queued_trigger: Option<Trigger>,
    last_round_at: u64,
    last_input_at: u64,
    last_voice_at: Option<u64>,
    last_silence_at: u64,
    last_delivery_at: u64,
    produced_at: VecDeque<u64>,
    topic_id: Option<String>,
    topic_streak: u8,

    model_error: Option<String>,
    rate_limited: bool,
    next_id: u64,
    unsaved: Unsaved,
}

impl LiveEngine {
    pub fn new(
        config: LiveAssistConfig,
        memory: MemoryStoreSnapshot,
        mut records: Vec<GenerationRecord>,
        model_ready: bool,
        now: u64,
    ) -> Self {
        // 队列不落盘：上次退出时还没处理的，现在已经没有对应候选。
        for record in &mut records {
            if record.status == RecordStatus::Pending {
                record.status = RecordStatus::Ignored;
                record.note = "应用关闭时未处理".into();
            }
        }
        Self {
            config,
            memory,
            records,
            model_ready,
            session: None,
            context: ContextWindowState::default(),
            timeline: Timeline::default(),
            planner: Planner::default(),
            tally: Tally::default(),
            pending: Vec::new(),
            outbox: VecDeque::new(),
            suggestions: VecDeque::new(),
            screen: Vec::new(),
            dismissed: VecDeque::new(),
            round: None,
            queued_trigger: None,
            last_round_at: 0,
            last_input_at: now,
            last_voice_at: None,
            last_silence_at: now,
            last_delivery_at: 0,
            produced_at: VecDeque::new(),
            topic_id: None,
            topic_streak: 0,
            model_error: None,
            rate_limited: false,
            // 记录 id 跨次启动保持唯一。
            next_id: now,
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

    pub fn records(&self) -> &[GenerationRecord] {
        &self.records
    }

    pub fn session(&self) -> Option<Session> {
        self.session
    }

    /// 本场话轮，新的在后。结束后保留到下次开播。
    pub fn turns(&self) -> &[Turn] {
        self.timeline.turns()
    }

    pub fn pending(&self) -> &[Candidate] {
        &self.pending
    }

    /// 仅提词模式下，给主播看的“弹幕可能会这样问”。新的在前。
    pub fn suggestions(&self) -> impl Iterator<Item = &Candidate> {
        self.suggestions.iter()
    }

    /// 新的在后。
    pub fn screen(&self) -> &[ScreenItem] {
        &self.screen
    }

    pub fn generating(&self) -> bool {
        self.round.is_some()
    }

    pub fn model_ready(&self) -> bool {
        self.model_ready
    }

    pub fn model_error(&self) -> Option<&str> {
        self.model_error.as_deref()
    }

    /// 最近一次触发因为每分钟上限而跳过。
    pub fn rate_limited(&self) -> bool {
        self.rate_limited
    }

    /// 本场拦截条数。
    pub fn blocked_count(&self) -> usize {
        self.tally.blocked
    }

    pub fn silence_ms(&self, now: u64) -> u64 {
        now.saturating_sub(self.last_input_at)
    }

    pub fn prompter(&self, now: u64) -> Option<Prompter> {
        let topic = self.current_topic().or_else(|| {
            let stage = self.stage(now);
            self.config
                .active_topics()
                .find(|topic| topic.stage == stage)
                .or_else(|| self.config.active_topics().next())
        })?;
        Some(Prompter {
            stage: topic.stage,
            title: topic.title.clone(),
            talking_point: topic.host_talking_point.clone(),
            avoid: topic.unsuitable_content.clone(),
            others: self.config.active_topics().count() - 1,
        })
    }

    pub fn take_unsaved(&mut self) -> Unsaved {
        std::mem::take(&mut self.unsaved)
    }

    // ---- 配置与记忆 ----

    pub fn update_config(&mut self, edit: impl FnOnce(&mut LiveAssistConfig)) {
        let mut next = self.config.clone();
        edit(&mut next);
        next.normalize();
        if next == self.config {
            return;
        }
        self.config = next;
        self.unsaved.config = true;
        // 切到别的输出方式后，未投递的内容重新按新方式处理。
        if self.config.safety.output_mode != OutputMode::AutoAssist {
            self.pending.extend(self.outbox.drain(..));
        }
        if self.config.safety.output_mode == OutputMode::PromptOnly {
            for candidate in std::mem::take(&mut self.pending) {
                self.set_status(candidate.id, RecordStatus::Ignored, "切换为仅提词");
            }
        }
    }

    pub fn update_memory(&mut self, edit: impl FnOnce(&mut MemoryStoreSnapshot)) {
        let before = self.memory.clone();
        edit(&mut self.memory);
        self.unsaved.memory |= self.memory != before;
    }

    pub fn set_model_ready(&mut self, ready: bool) {
        self.model_ready = ready;
        self.model_error = None;
    }

    pub fn clear_records(&mut self) {
        // 仍在待审的候选要保留记录，否则处理结果无处可写。
        self.records
            .retain(|record| record.status == RecordStatus::Pending);
        self.unsaved.records = true;
    }

    // ---- 场次 ----

    pub fn start(&mut self, demo: bool, now: u64) {
        if self.session.is_some() {
            return;
        }
        self.session = Some(Session {
            started_at: now,
            demo,
            paused: false,
        });
        self.context.clear();
        self.timeline = Timeline::default();
        self.planner = Planner::default();
        self.tally = Tally::default();
        self.screen.clear();
        self.suggestions.clear();
        self.dismissed.clear();
        self.produced_at.clear();
        self.topic_id = None;
        self.topic_streak = 0;
        self.last_round_at = 0;
        self.last_voice_at = None;
        self.last_input_at = now;
        self.last_silence_at = now;
        self.rate_limited = false;
    }

    /// 结束直播：放弃未处理的候选，并把本场汇总写入场次摘要。
    pub fn end(&mut self, now: u64) {
        let Some(session) = self.session.take() else {
            return;
        };
        self.round = None;
        self.queued_trigger = None;
        self.pending.extend(self.outbox.drain(..));
        for candidate in std::mem::take(&mut self.pending) {
            self.set_status(candidate.id, RecordStatus::Ignored, "直播结束时未处理");
        }
        let tally = std::mem::take(&mut self.tally);
        if session.demo || tally.voice + tally.delivered == 0 {
            return;
        }

        let label = date_time_label(now);
        let mut summary = format!(
            "时长 {}，主播语音 {} 段；上屏 {} 条（改写 {}），忽略 {}，拦截 {}。",
            duration_label(now.saturating_sub(session.started_at)),
            tally.voice,
            tally.delivered,
            tally.rewritten,
            tally.ignored,
            tally.blocked,
        );
        if !tally.topics.is_empty() {
            summary.push_str(&format!("聊到：{}。", tally.topics.join("、")));
        }
        self.memory.write(
            MemoryWrite {
                layer: MemoryLayer::SessionRecap,
                summary,
                evidence: vec!["本场互动记录".into()],
                confidence: 1.0,
                stability: MemoryStability::SingleObservation,
                pollution_risks: vec![],
                audience_id: None,
                title: Some(self.config.current_plan().title.clone()),
            },
            &label,
        );
        let mut regulars: Vec<_> = tally
            .regulars
            .into_iter()
            .filter(|(_, lines)| lines.len() >= PROFILE_OBSERVATIONS)
            .collect();
        regulars.sort();
        for (audience_id, lines) in regulars {
            let quotes: String = lines[lines.len() - PROFILE_QUOTES..]
                .iter()
                .map(|line| {
                    let line: String = line.chars().take(PROFILE_QUOTE_CHARS).collect();
                    format!("「{line}」")
                })
                .collect();
            self.memory.write(
                MemoryWrite {
                    layer: MemoryLayer::AudienceProfile,
                    summary: format!("之前说过{quotes}"),
                    evidence: vec![format!("{label} 场次上屏 {} 条", lines.len())],
                    confidence: 0.6,
                    stability: MemoryStability::Repeated,
                    pollution_risks: vec!["单场归纳".into()],
                    audience_id: Some(audience_id),
                    title: None,
                },
                &label,
            );
        }
        self.unsaved.memory = true;
    }

    /// 暂停后不再生成和自动上屏；已有候选仍可处理。
    pub fn set_paused(&mut self, paused: bool, now: u64) {
        if let Some(session) = &mut self.session {
            session.paused = paused;
            self.round = None;
            self.queued_trigger = None;
            self.last_input_at = now;
            self.last_silence_at = now;
        }
    }

    // ---- 输入 ----

    /// 主播语音文本。未开播时会先开播。
    pub fn submit_voice(&mut self, text: &str, now: u64) -> Option<GenerationJob> {
        if text.trim().is_empty() {
            return None;
        }
        self.start(false, now);
        self.accept_input(ContextSourceKind::Voice, text, now);
        self.last_voice_at = Some(now);
        self.tally.voice += 1;
        self.request_round(Trigger::Voice, now)
    }

    /// Echo-Live 文本：增强上下文；主播一分钟内没说话时才单独触发。
    pub fn submit_echo_live(&mut self, text: &str, now: u64) -> Option<GenerationJob> {
        if self.session.is_none() || text.trim().is_empty() {
            return None;
        }
        self.accept_input(ContextSourceKind::EchoLive, text, now);
        let voice_active = self
            .last_voice_at
            .is_some_and(|last| now.saturating_sub(last) < VOICE_PRIORITY_MS);
        if voice_active {
            None
        } else {
            self.request_round(Trigger::EchoLive, now)
        }
    }

    fn accept_input(&mut self, source: ContextSourceKind, text: &str, now: u64) {
        self.context.submit(
            ContextEventInput {
                source,
                content: text.to_string(),
            },
            now,
        );
        let kind = match source {
            ContextSourceKind::EchoLive => TurnKind::EchoLive,
            ContextSourceKind::Voice | ContextSourceKind::Vision => TurnKind::Voice,
        };
        self.timeline.open(kind, text.trim().to_string(), now);
        self.last_input_at = now;
    }

    /// 手动救场：不受每分钟上限约束。
    pub fn rescue(&mut self, rescue: Rescue, now: u64) -> Option<GenerationJob> {
        self.request_round(Trigger::Rescue(rescue), now)
    }

    /// 定期调用：过期候选、冷场检测、自动投递节奏、请求超时。
    pub fn tick(&mut self, now: u64) -> Option<GenerationJob> {
        let session = self.session?;
        let (expired, kept) = std::mem::take(&mut self.pending)
            .into_iter()
            .partition::<Vec<_>, _>(|item| now.saturating_sub(item.created_at) > PENDING_TTL_MS);
        self.pending = kept;
        for candidate in expired {
            self.set_status(candidate.id, RecordStatus::Ignored, "超过 2 分钟未处理");
        }
        if session.paused {
            return None;
        }

        if now.saturating_sub(self.last_delivery_at) >= DELIVERY_GAP_MS
            && let Some(candidate) = self.outbox.pop_front()
        {
            self.deliver(candidate, RecordStatus::Adopted, "自动上屏", now);
        }

        if let Some(round) = &self.round {
            if now.saturating_sub(round.started_at) > GENERATION_TIMEOUT_MS {
                let id = round.id;
                return self.finish_generation(id, Err("请求超时".into()), now);
            }
            return None;
        }
        if let Some(trigger) = self.queued_trigger.take() {
            return self.request_round(trigger, now);
        }

        let wait = u64::from(self.config.safety.silence_trigger_seconds) * 1_000;
        let quiet = self.silence_ms(now);
        if wait > 0
            && quiet >= wait
            && now.saturating_sub(self.last_silence_at) >= wait
            && self.pending.len() < 3
        {
            self.last_silence_at = now;
            return self.request_round(
                Trigger::Silence {
                    seconds: quiet / 1_000,
                },
                now,
            );
        }
        None
    }

    // ---- 生成 ----

    fn request_round(&mut self, trigger: Trigger, now: u64) -> Option<GenerationJob> {
        let session = self.session?;
        if session.paused {
            return None;
        }
        let manual = matches!(trigger, Trigger::Rescue(_));
        let too_soon = !manual && now.saturating_sub(self.last_round_at) < ROUND_GAP_MS;
        if self.round.is_some() || too_soon {
            // 手动救场不会被随后的自动触发顶掉。
            if manual || !matches!(self.queued_trigger, Some(Trigger::Rescue(_))) {
                self.queued_trigger = Some(trigger);
            }
            return None;
        }

        let limit = if manual { 1 } else { self.remaining_quota(now) };
        self.rate_limited = limit == 0;
        if limit == 0 {
            return None;
        }

        let events = self.context.snapshot(now);
        let latest = events
            .first()
            .map(|event| event.summary.clone())
            .unwrap_or_default();
        let rhythm = match trigger {
            Trigger::Silence { .. } => Rhythm::Cold,
            _ => infer_rhythm(&latest, events.len()),
        };
        self.choose_topic(topic_stage(rhythm, now.saturating_sub(session.started_at)));
        let topic = self.current_topic().cloned();
        let Plan { intents, .. } = self.planner.plan(&PlanInput {
            config: &self.config,
            memory: &self.memory,
            trigger,
            latest: &latest,
            recent_events: events.len(),
            topic: topic.as_ref(),
            limit,
            now,
        });
        if intents.is_empty() {
            return None;
        }

        self.last_round_at = now;
        let id = self.allocate_id();
        let job = self.model_ready.then(|| GenerationJob {
            id,
            prompt: prompt::build(&PromptInput {
                config: &self.config,
                memory: &self.memory,
                events: &events,
                intents: &intents,
                topic: topic.as_ref(),
                recent: self.recent_output().collect(),
                dismissed: self.dismissed.iter().map(String::as_str).collect(),
                trigger: trigger.label(),
            }),
        });
        let (turn, quote) = match trigger {
            Trigger::Voice | Trigger::EchoLive => (self.timeline.last_input(), latest),
            Trigger::Silence { .. } | Trigger::Rescue(_) => (None, String::new()),
        };
        let round = Round {
            id,
            started_at: now,
            trigger,
            turn,
            quote,
            topic_id: topic.map(|topic| topic.id),
            intents,
        };
        if job.is_some() {
            self.round = Some(round);
        } else {
            let items = self.local_items(&round);
            self.accept_items(&round, items, true, now);
        }
        job
    }

    /// 送回模型结果。失败时退回本地模板；已作废的请求直接忽略。
    pub fn finish_generation(
        &mut self,
        id: u64,
        result: Result<String, String>,
        now: u64,
    ) -> Option<GenerationJob> {
        let round = self.round.take_if(|round| round.id == id)?;
        match result.and_then(|raw| prompt::parse(&raw, &round.intents)) {
            Ok(items) => {
                self.model_error = None;
                self.accept_items(&round, items, false, now);
            }
            Err(error) => {
                self.model_error = Some(error);
                let items = self.local_items(&round);
                self.accept_items(&round, items, true, now);
            }
        }
        self.queued_trigger
            .take()
            .and_then(|trigger| self.request_round(trigger, now))
    }

    fn local_items(&self, round: &Round) -> Vec<Generated> {
        let topic = round
            .topic_id
            .as_ref()
            .and_then(|id| self.config.topic_cards.iter().find(|topic| &topic.id == id));
        let mut used: Vec<String> = self.settled_output().map(String::from).collect();
        round
            .intents
            .iter()
            .map(|intent| {
                let mut rng = Rng::new(&format!("{}:{}", round.id, intent.audience_id));
                // 模板有限，优先换一句没用过的。
                let content = (0..12)
                    .map(|_| local::content(intent, topic, &mut rng))
                    .find(|line| !used.contains(line))
                    .unwrap_or_else(|| local::content(intent, None, &mut rng));
                used.push(content.clone());
                Generated {
                    amount: local::amount(intent),
                    content,
                    intent: intent.clone(),
                }
            })
            .collect()
    }

    fn accept_items(&mut self, round: &Round, items: Vec<Generated>, local: bool, now: u64) {
        if items.is_empty() {
            return;
        }
        let turn = round.turn.unwrap_or_else(|| {
            self.timeline
                .open(TurnKind::Rescue, round.trigger.label(), now)
        });
        for Generated {
            intent,
            content,
            amount,
        } in items
        {
            let review = safety::review(
                &content,
                intent.kind,
                &self.config,
                &self.memory.host_profile,
                self.settled_output(),
            );
            let candidate = Candidate {
                id: self.allocate_id(),
                kind: intent.kind,
                audience_id: intent.audience_id,
                audience_name: intent.audience_name,
                group_name: intent.group_name,
                reaction: intent.reaction,
                style: intent.style.first().cloned().unwrap_or_default(),
                remembered: intent.remembered,
                content,
                amount,
                trigger: round.trigger.label(),
                turn,
                quote: round.quote.clone(),
                tags: review.tags,
                similarity: review.similarity,
                created_at: now,
                local,
            };
            let mode = self.config.safety.output_mode;
            let (status, note) = match (&review.blocked, mode) {
                (Some(reason), _) => (RecordStatus::Blocked, reason.clone()),
                (None, OutputMode::PromptOnly) => (RecordStatus::Prompted, String::new()),
                (None, _) => (RecordStatus::Pending, String::new()),
            };
            self.record(&candidate, status, note, now);
            if status == RecordStatus::Blocked {
                self.tally.blocked += 1;
                continue;
            }

            self.produced_at.push_back(now);
            self.track_topic(round, intent.on_topic);
            match mode {
                OutputMode::PromptOnly => {
                    self.suggestions.push_front(candidate);
                    self.suggestions.truncate(MAX_SUGGESTIONS);
                }
                OutputMode::AutoAssist if candidate.tags.is_empty() => {
                    self.outbox.push_back(candidate);
                }
                _ => self.pending.push(candidate),
            }
        }
        while self.pending.len() > MAX_PENDING {
            let dropped = self.pending.remove(0);
            self.set_status(
                dropped.id,
                RecordStatus::Ignored,
                "候选过多，自动移除最早的一条",
            );
        }
    }

    fn remaining_quota(&mut self, now: u64) -> usize {
        while self
            .produced_at
            .front()
            .is_some_and(|at| now.saturating_sub(*at) >= RATE_WINDOW_MS)
        {
            self.produced_at.pop_front();
        }
        usize::from(self.config.safety.max_generated_per_minute)
            .saturating_sub(self.produced_at.len())
    }

    /// 最近上屏、待审和提词里的文字，新的在前。
    fn recent_output(&self) -> impl Iterator<Item = &str> {
        self.pending
            .iter()
            .rev()
            .chain(self.outbox.iter().rev())
            .chain(&self.suggestions)
            .map(|candidate| candidate.content.as_str())
            .chain(
                self.screen
                    .iter()
                    .rev()
                    .take(30)
                    .map(|item| item.content.as_str()),
            )
    }

    /// 不该再出现的文字：近期已有的，加上被人工忽略的。
    fn settled_output(&self) -> impl Iterator<Item = &str> {
        self.recent_output()
            .chain(self.dismissed.iter().map(String::as_str))
    }

    // ---- 话题 ----

    fn stage(&self, now: u64) -> TopicStage {
        let elapsed = self
            .session
            .map_or(0, |session| now.saturating_sub(session.started_at));
        topic_stage(Rhythm::Steady, elapsed)
    }

    fn current_topic(&self) -> Option<&TopicCard> {
        let id = self.topic_id.as_ref()?;
        self.config.active_topics().find(|topic| &topic.id == id)
    }

    /// 选出这一轮围绕的话题：阶段匹配优先，同一话题连续达到上限就换。
    fn choose_topic(&mut self, stage: TopicStage) {
        let exhausted = self.topic_streak >= self.config.safety.max_consecutive_per_topic;
        let topics: Vec<&TopicCard> = self.config.active_topics().collect();
        let pool: Vec<&&TopicCard> = topics.iter().filter(|topic| topic.stage == stage).collect();
        let pool = if pool.is_empty() {
            topics
                .iter()
                .filter(|topic| topic.stage == TopicStage::Middle)
                .collect()
        } else {
            pool
        };
        let current = pool
            .iter()
            .position(|topic| Some(&topic.id) == self.topic_id.as_ref());
        let next = match current {
            Some(index) if !exhausted => Some(index),
            Some(index) if pool.len() > 1 => Some((index + 1) % pool.len()),
            // 只有这一张：先歇一轮。
            Some(_) => None,
            None if pool.is_empty() => None,
            None => Some(0),
        };
        let next = next.map(|index| pool[index].id.clone());
        if next != self.topic_id {
            self.topic_id = next;
            self.topic_streak = 0;
        }
    }

    /// 操作者手动换下一张话题卡，不受阶段限制。
    pub fn next_topic(&mut self, now: u64) {
        let shown = self.prompter(now).map(|prompter| prompter.title);
        let topics: Vec<&TopicCard> = self.config.active_topics().collect();
        let Some(index) = topics
            .iter()
            .position(|topic| Some(&topic.title) == shown.as_ref())
        else {
            return;
        };
        self.topic_id = Some(topics[(index + 1) % topics.len()].id.clone());
        self.topic_streak = 0;
    }

    fn track_topic(&mut self, round: &Round, on_topic: bool) {
        if !on_topic {
            self.topic_streak = 0;
            return;
        }
        if round.topic_id == self.topic_id {
            self.topic_streak = self.topic_streak.saturating_add(1);
        }
        let title = round
            .topic_id
            .as_ref()
            .and_then(|id| self.config.topic_cards.iter().find(|topic| &topic.id == id))
            .map(|topic| topic.title.clone());
        if let Some(title) = title
            && !self.tally.topics.contains(&title)
        {
            self.tally.topics.push(title);
        }
    }

    // ---- 审核与投递 ----

    pub fn adopt(&mut self, id: u64, now: u64) {
        if let Some(candidate) = self.take_pending(id) {
            self.deliver(candidate, RecordStatus::Adopted, "人工采用", now);
        }
    }

    /// 改写后上屏。触碰安全规则时拒绝，候选保留。
    pub fn rewrite(&mut self, id: u64, text: &str, now: u64) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() {
            return Err("内容不能为空".into());
        }
        if let Some(reason) = safety::violated_rule(text, &self.config, &self.memory.host_profile) {
            return Err(format!("未上屏：{reason}"));
        }
        let Some(mut candidate) = self.take_pending(id) else {
            return Err("这条候选已经不在队列里".into());
        };
        if candidate.content == text {
            self.deliver(candidate, RecordStatus::Adopted, "人工采用", now);
            return Ok(());
        }
        let note = format!("原文：{}", candidate.content);
        candidate.content = text.to_string();
        if let Some(record) = self.record_mut(id) {
            record.content = text.to_string();
        }
        self.tally.rewritten += 1;
        self.deliver(candidate, RecordStatus::Rewritten, &note, now);
        Ok(())
    }

    pub fn ignore(&mut self, id: u64) {
        if let Some(candidate) = self.take_pending(id) {
            self.dismissed.push_front(candidate.content);
            self.dismissed.truncate(MAX_DISMISSED);
            self.set_status(id, RecordStatus::Ignored, "人工忽略");
        }
    }

    fn take_pending(&mut self, id: u64) -> Option<Candidate> {
        let index = self
            .pending
            .iter()
            .position(|candidate| candidate.id == id)?;
        Some(self.pending.remove(index))
    }

    fn deliver(&mut self, candidate: Candidate, status: RecordStatus, note: &str, now: u64) {
        self.set_status(candidate.id, status, note);
        self.last_delivery_at = now;
        self.tally.delivered += 1;
        let demo = self.session.is_some_and(|session| session.demo);
        if candidate.remembered {
            self.tally
                .regulars
                .entry(candidate.audience_id)
                .or_default()
                .push(candidate.content.clone());
        }
        self.screen.push(ScreenItem {
            id: candidate.id,
            turn: candidate.turn,
            kind: candidate.kind,
            audience_name: candidate.audience_name,
            content: candidate.content,
            amount: candidate.amount,
            shown_at: now,
            memorable: (!demo && !candidate.remembered).then_some(candidate.style),
        });
        if self.screen.len() > MAX_SCREEN {
            self.screen.remove(0);
        }
    }

    /// 把一位上屏过的观众记为熟客。
    pub fn remember_audience(&mut self, screen_id: u64, now: u64) -> Option<String> {
        let item = self.screen.iter().find(|item| item.id == screen_id)?;
        let (name, style) = (item.audience_name.clone(), item.memorable.clone()?);
        if self
            .memory
            .remember_audience(&name, &style, &date_time_label(now))
        {
            self.unsaved.memory = true;
        }
        for item in &mut self.screen {
            if item.audience_name == name {
                item.memorable = None;
            }
        }
        Some(name)
    }

    // ---- 记录 ----

    fn record(&mut self, candidate: &Candidate, status: RecordStatus, note: String, now: u64) {
        let (session, demo) = self
            .session
            .map_or((0, false), |session| (session.started_at, session.demo));
        self.records.insert(
            0,
            GenerationRecord {
                id: candidate.id.to_string(),
                happened_at: date_time_label(now),
                kind: candidate.kind,
                content: candidate.content.clone(),
                audience_name: candidate.audience_name.clone(),
                audience_group_name: candidate.group_name.clone(),
                trigger_reason: candidate.trigger.clone(),
                status,
                risk_tags: candidate.tags.clone(),
                similarity: candidate.similarity,
                note,
                demo,
                session,
                turn: candidate.turn,
                quote: candidate.quote.clone(),
            },
        );
        self.records.truncate(MAX_GENERATION_RECORDS);
        self.unsaved.records = true;
    }

    fn record_mut(&mut self, id: u64) -> Option<&mut GenerationRecord> {
        let id = id.to_string();
        self.records.iter_mut().find(|record| record.id == id)
    }

    fn set_status(&mut self, id: u64, status: RecordStatus, note: &str) {
        if status == RecordStatus::Ignored {
            self.tally.ignored += 1;
        }
        if let Some(record) = self.record_mut(id) {
            record.status = status;
            record.note = note.to_string();
            self.unsaved.records = true;
        }
    }

    fn allocate_id(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::memory::{MemoryWriteStatus, empty_memory};
    use serde_json::{Value, json};

    const T0: u64 = 1_700_000_000_000;

    fn engine(model_ready: bool) -> LiveEngine {
        let mut config = default_config();
        config.safety.channels = crate::config::Channels {
            gift: false,
            super_chat: false,
            membership: false,
        };
        LiveEngine::new(config, empty_memory(), vec![], model_ready, T0)
    }

    fn mode(engine: &mut LiveEngine, mode: OutputMode) {
        engine.update_config(|config| config.safety.output_mode = mode);
    }

    /// 按提示词里的 intents 逐条回应。
    fn reply(job: &GenerationJob, content: impl Fn(usize) -> String) -> Result<String, String> {
        let prompt: Value = serde_json::from_str(&job.prompt).unwrap();
        let items: Vec<_> = prompt["intents"]
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, intent)| {
                json!({"audienceId": intent["audienceId"], "content": content(index)})
            })
            .collect();
        Ok(json!({ "items": items }).to_string())
    }

    fn line(index: usize) -> String {
        [
            "门后面是什么呀",
            "这关我卡了三天",
            "慢慢来不急",
            "要不先存档",
        ][index % 4]
            .into()
    }

    #[test]
    fn voice_reaches_review_then_screen() {
        let mut engine = engine(true);
        let job = engine
            .submit_voice("这里有个隐藏门，我完全没注意到", T0)
            .unwrap();
        assert!(job.prompt.contains("隐藏门"));
        assert!(engine.generating());
        engine.finish_generation(job.id, reply(&job, line), T0 + 1_000);

        assert!(!engine.pending().is_empty());
        assert!(engine.screen().is_empty(), "审核前不能上屏");
        let candidate = engine.pending()[0].clone();
        assert!(!candidate.local);
        assert_eq!(candidate.trigger, "主播语音");

        engine.adopt(candidate.id, T0 + 2_000);
        assert_eq!(engine.screen()[0].content, candidate.content);
        let record = engine
            .records()
            .iter()
            .find(|r| r.id == candidate.id.to_string());
        assert_eq!(record.unwrap().status, RecordStatus::Adopted);
    }

    #[test]
    fn without_a_model_local_lines_are_used_immediately() {
        let mut engine = engine(false);
        assert_eq!(engine.submit_voice("关键时刻", T0), None);
        assert!(engine.pending().iter().all(|candidate| candidate.local));
        assert!(!engine.pending().is_empty());
        assert_eq!(engine.model_error(), None);
    }

    #[test]
    fn model_failure_falls_back_and_is_reported_until_recovery() {
        let mut engine = engine(true);
        let job = engine.submit_voice("你好", T0).unwrap();
        engine.finish_generation(job.id, Err("HTTP 401".into()), T0 + 100);
        assert_eq!(engine.model_error(), Some("HTTP 401"));
        assert!(engine.pending()[0].local);

        let job = engine.submit_voice("关键时刻", T0 + 10_000).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 11_000);
        assert_eq!(engine.model_error(), None);
    }

    #[test]
    fn unsafe_results_are_blocked_with_a_reason() {
        let mut engine = engine(true);
        let job = engine.submit_voice("你好", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, |_| "主播你好蠢".into()), T0 + 100);
        assert!(engine.pending().is_empty());
        assert_eq!(engine.blocked_count(), 1);
        assert_eq!(engine.records()[0].status, RecordStatus::Blocked);
        assert_eq!(engine.records()[0].note, "禁止攻击主播");
    }

    #[test]
    fn duplicates_within_one_batch_are_blocked() {
        let mut engine = engine(true);
        let job = engine.submit_voice("关键时刻", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, |_| "门后面是什么".into()), T0 + 100);
        assert_eq!(engine.pending().len(), 1);
        assert!(engine.blocked_count() > 0);
    }

    #[test]
    fn rate_limit_caps_candidates_per_minute() {
        let mut engine = engine(false);
        engine.update_config(|config| config.safety.max_generated_per_minute = 3);
        for step in 0..8 {
            engine.submit_voice("关键时刻", T0 + step * 5_000);
        }
        assert!(engine.records().len() <= 3 + engine.blocked_count());
        assert!(engine.rate_limited());
        // 手动救场不受限。
        let before = engine.records().len();
        engine.rescue(Rescue::Question, T0 + 41_000);
        assert_eq!(engine.records().len(), before + 1);
        // 一分钟后恢复。
        engine.submit_voice("关键时刻", T0 + 130_000);
        assert!(!engine.rate_limited());
    }

    #[test]
    fn bursts_are_coalesced_into_the_next_round() {
        let mut engine = engine(true);
        let first = engine.submit_voice("第一句", T0).unwrap();
        assert_eq!(engine.submit_voice("第二句", T0 + 500), None);
        assert_eq!(engine.submit_voice("第三句", T0 + 900), None);
        // 首轮结束时间隔仍太短，等下一次 tick。
        assert_eq!(
            engine.finish_generation(first.id, reply(&first, line), T0 + 1_000),
            None
        );
        assert_eq!(engine.tick(T0 + 2_000), None);
        let second = engine.tick(T0 + 5_000).unwrap();
        assert!(second.prompt.contains("第二句") && second.prompt.contains("第三句"));
    }

    #[test]
    fn silence_triggers_a_rescue_line_and_can_be_disabled() {
        let mut engine = engine(true);
        engine.start(false, T0);
        assert_eq!(engine.tick(T0 + 44_000), None);
        let job = engine.tick(T0 + 45_000).unwrap();
        assert!(job.prompt.contains("沉默 45 秒"));
        engine.finish_generation(job.id, reply(&job, line), T0 + 46_000);
        assert_eq!(engine.tick(T0 + 60_000), None, "不会立刻重复触发");

        engine.update_config(|config| config.safety.silence_trigger_seconds = 0);
        assert_eq!(engine.tick(T0 + 200_000), None);
    }

    #[test]
    fn echo_live_enriches_but_does_not_interrupt_voice() {
        let mut engine = engine(true);
        assert_eq!(engine.submit_echo_live("未开播时忽略", T0), None);
        let job = engine.submit_voice("先聊两句", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 100);
        assert_eq!(engine.submit_echo_live("补充字幕", T0 + 10_000), None);
        assert!(
            engine
                .context
                .snapshot(T0 + 10_000)
                .iter()
                .any(|event| event.content == "补充字幕")
        );
        assert!(engine.submit_echo_live("主播只打字", T0 + 70_000).is_some());
    }

    #[test]
    fn pause_discards_the_round_and_stops_generation() {
        let mut engine = engine(true);
        let job = engine.submit_voice("你好", T0).unwrap();
        engine.set_paused(true, T0 + 100);
        assert_eq!(
            engine.finish_generation(job.id, reply(&job, line), T0 + 200),
            None
        );
        assert!(engine.pending().is_empty());
        assert_eq!(engine.submit_voice("继续说", T0 + 10_000), None);
        assert_eq!(engine.tick(T0 + 200_000), None);
        engine.set_paused(false, T0 + 200_000);
        assert!(engine.submit_voice("回来了", T0 + 201_000).is_some());
    }

    #[test]
    fn auto_output_paces_delivery_and_holds_flagged_items() {
        let mut engine = engine(true);
        engine.update_config(|config| {
            config.safety.output_mode = OutputMode::AutoAssist;
        });
        let job = engine.submit_voice("关键时刻", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 100);
        assert!(engine.screen().is_empty());
        engine.tick(T0 + 200);
        assert_eq!(engine.screen().len(), 1);
        engine.tick(T0 + 700);
        assert_eq!(engine.screen().len(), 1, "两条之间留出间隔");
        engine.tick(T0 + 2_800);
        assert_eq!(engine.screen().len(), 2);

        // 模拟付费一律进审核。
        let intent = Intent {
            audience_id: "x".into(),
            audience_name: "x".into(),
            group_name: "x".into(),
            style: vec![],
            background: String::new(),
            instructions: None,
            memory_scope: crate::config::MemoryScope::CurrentSessionOnly,
            remembered: false,
            kind: InteractionKind::Gift,
            reaction: Reaction::Spending,
            intensity: 3,
            on_topic: false,
        };
        let round = Round {
            id: 0,
            started_at: T0,
            trigger: Trigger::Voice,
            turn: None,
            quote: String::new(),
            topic_id: None,
            intents: vec![intent.clone()],
        };
        let before = engine.pending().len();
        let item = Generated {
            intent,
            content: "荧光棒 x1".into(),
            amount: None,
        };
        engine.accept_items(&round, vec![item], false, T0 + 3_000);
        assert_eq!(engine.pending().len(), before + 1);
    }

    #[test]
    fn prompt_only_never_queues_or_shows() {
        let mut engine = engine(false);
        mode(&mut engine, OutputMode::PromptOnly);
        engine.submit_voice("关键时刻", T0);
        engine.tick(T0 + 10_000);
        assert!(engine.pending().is_empty() && engine.screen().is_empty());
        assert!(engine.suggestions().count() > 0);
        assert_eq!(engine.records()[0].status, RecordStatus::Prompted);
    }

    #[test]
    fn switching_modes_moves_undelivered_items() {
        let mut engine = engine(false);
        mode(&mut engine, OutputMode::AutoAssist);
        engine.submit_voice("关键时刻", T0);
        mode(&mut engine, OutputMode::ManualReview);
        assert!(!engine.pending().is_empty());
        mode(&mut engine, OutputMode::PromptOnly);
        assert!(engine.pending().is_empty());
        assert!(
            engine
                .records()
                .iter()
                .all(|r| r.status != RecordStatus::Pending)
        );
    }

    #[test]
    fn rewrite_is_checked_and_keeps_the_original() {
        let mut engine = engine(false);
        engine.submit_voice("你好", T0);
        let candidate = engine.pending()[0].clone();
        assert!(engine.rewrite(candidate.id, "主播你好蠢", T0 + 1).is_err());
        assert_eq!(engine.pending().len(), 1, "被拒后候选保留");
        engine.rewrite(candidate.id, "换个说法", T0 + 1).unwrap();
        assert_eq!(engine.screen()[0].content, "换个说法");
        let record = &engine.records()[0];
        assert_eq!(record.status, RecordStatus::Rewritten);
        assert_eq!(record.note, format!("原文：{}", candidate.content));
    }

    #[test]
    fn stale_candidates_expire() {
        let mut engine = engine(false);
        engine.submit_voice("你好", T0);
        engine.set_paused(true, T0 + 1);
        engine.tick(T0 + PENDING_TTL_MS + 1);
        assert!(engine.pending().is_empty());
        assert_eq!(engine.records()[0].status, RecordStatus::Ignored);
    }

    #[test]
    fn topic_changes_after_consecutive_limit() {
        let mut engine = engine(false);
        engine.update_config(|config| {
            config.safety.max_consecutive_per_topic = 2;
            let mut second = crate::config::new_topic("second".into());
            second.title = "第二张".into();
            config.topic_cards.push(second);
            config.plans[0].topic_card_ids = vec!["topic-choice".into(), "second".into()];
        });
        engine.choose_topic(TopicStage::Middle);
        assert_eq!(engine.topic_id.as_deref(), Some("topic-choice"));
        engine.topic_streak = 2;
        engine.choose_topic(TopicStage::Middle);
        assert_eq!(engine.topic_id.as_deref(), Some("second"));

        engine.update_config(|config| {
            config.plans[0].topic_card_ids = vec!["second".into()];
        });
        engine.topic_streak = 2;
        engine.choose_topic(TopicStage::Middle);
        assert_eq!(engine.topic_id, None, "只有一张时歇一轮");
    }

    #[test]
    fn operator_can_switch_the_prompter() {
        let mut engine = engine(false);
        engine.start(false, T0);
        let first = engine.prompter(T0).unwrap();
        assert_eq!(first.stage, TopicStage::Opening);
        engine.next_topic(T0);
        assert_ne!(engine.prompter(T0).unwrap().title, first.title);
    }

    #[test]
    fn ending_writes_one_recap_and_quarantines_profile_guesses() {
        let mut engine = engine(false);
        engine.submit_voice("你好", T0);
        let id = engine.pending()[0].id;
        engine.adopt(id, T0 + 1);
        assert!(engine.remember_audience(id, T0 + 2).is_some());
        assert!(engine.remember_audience(id, T0 + 3).is_none());
        let audience = engine.memory().audience_profiles[0].clone();
        let lines = ["第一句", "第二句", "第三句", "第四句"].map(String::from);
        engine.tally.regulars.insert(audience.id, lines.into());

        engine.end(T0 + 600_000);

        assert!(engine.session().is_none());
        assert_eq!(engine.memory().session_recaps.len(), 1);
        assert!(
            engine.memory().session_recaps[0]
                .summary
                .contains("时长 10:00")
        );
        assert!(engine.memory().audience_profiles[0].memories.is_empty());
        let guess = &engine.memory().write_records[0];
        assert_eq!(guess.status, MemoryWriteStatus::Quarantined);
        assert_eq!(guess.summary, "之前说过「第二句」「第三句」「第四句」");
    }

    #[test]
    fn regulars_are_remembered_by_what_reached_the_screen() {
        let mut engine = engine(true);
        engine.update_memory(|memory| {
            memory.remember_audience("小满", "接梗", "12-23 20:00:00");
        });
        let id = engine.memory().audience_profiles[0].id.clone();
        for step in 0..30 {
            let now = T0 + step * 60_000;
            let job = engine.submit_voice("关键时刻", now).unwrap();
            engine.finish_generation(job.id, reply(&job, |i| format!("{step}{i}")), now + 1);
            for candidate in engine.pending().to_vec() {
                engine.adopt(candidate.id, now + 2);
            }
        }
        let said: Vec<_> = engine
            .records()
            .iter()
            .filter(|record| record.audience_name == "小满")
            .map(|record| record.content.clone())
            .collect();
        assert_eq!(engine.tally.regulars[&id].len(), said.len());
        assert!(engine.tally.regulars[&id].contains(&said[0]));
    }

    #[test]
    fn ignored_lines_do_not_come_back_this_session() {
        let mut engine = engine(true);
        let job = engine.submit_voice("你好", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 100);
        let ignored = engine.pending()[0].clone();
        engine.ignore(ignored.id);

        let job = engine.submit_voice("继续", T0 + 20_000).unwrap();
        let prompt: Value = serde_json::from_str(&job.prompt).unwrap();
        assert_eq!(prompt["dismissed"], json!([ignored.content]));
        engine.finish_generation(job.id, reply(&job, line), T0 + 20_100);
        assert_eq!(engine.blocked_count(), 1);
        assert_ne!(
            engine.pending().first().map(|c| &c.content),
            Some(&ignored.content)
        );

        // 只在本场有效。
        engine.end(T0 + 30_000);
        let job = engine.submit_voice("你好", T0 + 40_000).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 40_100);
        assert_eq!(engine.pending()[0].content, ignored.content);
    }

    #[test]
    fn host_taboos_are_blocked_like_banned_phrases() {
        let mut engine = engine(true);
        engine.update_memory(|memory| {
            memory.host_profile.taboo_topics = vec!["前任".into(), " ".into()];
        });
        let job = engine.submit_voice("你好", T0).unwrap();
        engine.finish_generation(job.id, reply(&job, |_| "讲讲你前任".into()), T0 + 100);
        assert_eq!(engine.records()[0].status, RecordStatus::Blocked);

        let job = engine.submit_voice("继续", T0 + 20_000).unwrap();
        engine.finish_generation(job.id, reply(&job, line), T0 + 20_100);
        let id = engine.pending()[0].id;
        assert!(engine.rewrite(id, "你前任呢", T0 + 21_000).is_err());
    }

    #[test]
    fn demo_and_empty_sessions_leave_memory_alone() {
        let mut engine = engine(false);
        engine.start(true, T0);
        engine.submit_voice("演练台词", T0);
        let id = engine.pending()[0].id;
        engine.adopt(id, T0 + 1);
        assert!(engine.records()[0].demo);
        assert!(engine.remember_audience(id, T0 + 1).is_none());
        engine.end(T0 + 60_000);
        engine.start(false, T0 + 70_000);
        engine.end(T0 + 80_000);
        assert_eq!(engine.memory(), &empty_memory());
        assert!(!engine.take_unsaved().memory);
    }

    #[test]
    fn output_knows_which_turn_it_answers() {
        let mut engine = engine(false);
        engine.submit_voice("今天先聊聊那张地图", T0);
        let answer = engine.pending()[0].clone();
        assert_eq!(engine.turns()[0].id, answer.turn);
        assert_eq!(answer.quote, "今天先聊聊那张地图");
        engine.adopt(answer.id, T0 + 1);
        assert_eq!(engine.screen()[0].turn, answer.turn);

        // 救场没有对应的话，自成一个话轮。
        engine.rescue(Rescue::Question, T0 + 10_000);
        let rescue = engine.turns().last().unwrap();
        assert_eq!(rescue.kind, TurnKind::Rescue);
        let line = engine.pending().last().unwrap();
        assert_eq!((line.turn, line.quote.as_str()), (rescue.id, ""));

        let record = &engine.records()[0];
        assert_eq!((record.session, record.turn), (T0, rescue.id));
    }

    #[test]
    fn leftover_pending_records_are_closed_on_start() {
        let mut first = engine(false);
        first.submit_voice("今天先聊聊那张地图", T0);
        let left = first.records().to_vec();
        assert!(
            left.iter()
                .any(|record| record.status == RecordStatus::Pending)
        );

        let next = LiveEngine::new(default_config(), empty_memory(), left, false, T0 + 1_000);
        assert!(next.pending().is_empty());
        assert!(
            next.records()
                .iter()
                .all(|record| record.status != RecordStatus::Pending)
        );
    }

    #[test]
    fn outline_reaches_the_prompt() {
        let mut engine = engine(true);
        engine.update_config(|config| {
            config.outline.opening = "先报平安".into();
            config.outline.interaction_points = vec!["投票选地图".into()];
            config.outline.closing = "预告周五联动".into();
        });
        let prompt = engine.submit_voice("今天先聊聊", T0).unwrap().prompt;
        for part in ["先报平安", "投票选地图", "预告周五联动"] {
            assert!(prompt.contains(part), "缺少 {part}");
        }
    }
}
