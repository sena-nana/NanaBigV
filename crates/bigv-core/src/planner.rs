//! 观众模拟编排：决定这一轮由谁、以什么方式互动，不生成文字。

use crate::config::{
    AudienceGroup, Channels, LiveAssistConfig, MemoryScope, TopicCard, TopicStage,
};
use crate::memory::{Level, MemoryStoreSnapshot, Relationship};
use crate::rng::Rng;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const MEMBERS_PER_GROUP: usize = 8;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum InteractionKind {
    #[default]
    Danmaku,
    Gift,
    SuperChat,
    Membership,
}

impl InteractionKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Danmaku => "弹幕",
            Self::Gift => "礼物",
            Self::SuperChat => "SC",
            Self::Membership => "舰长",
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum Reaction {
    Agreement,
    Question,
    Joke,
    Roast,
    Advice,
    Support,
    Spending,
    MembershipEntry,
}

impl Reaction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Agreement => "附和",
            Self::Question => "提问",
            Self::Joke => "接梗",
            Self::Roast => "轻吐槽",
            Self::Advice => "建议",
            Self::Support => "捧场",
            Self::Spending => "送礼",
            Self::MembershipEntry => "上舰",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rhythm {
    Cold,
    Steady,
    Peak,
    Closing,
}

impl Rhythm {
    pub fn label(self) -> &'static str {
        match self {
            Self::Cold => "冷场",
            Self::Steady => "平稳",
            Self::Peak => "高潮",
            Self::Closing => "收尾",
        }
    }
}

/// 操作者手动救场时指定的互动方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rescue {
    Question,
    Praise,
    Passerby,
    Roast,
}

impl Rescue {
    pub const ALL: [Self; 4] = [Self::Question, Self::Praise, Self::Passerby, Self::Roast];

    pub fn label(self) -> &'static str {
        match self {
            Self::Question => "提问",
            Self::Praise => "捧场",
            Self::Passerby => "路人",
            Self::Roast => "吐槽",
        }
    }

    fn reaction(self) -> Reaction {
        match self {
            Self::Question | Self::Passerby => Reaction::Question,
            Self::Praise => Reaction::Support,
            Self::Roast => Reaction::Roast,
        }
    }
}

/// 为什么开始这一轮。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Voice,
    EchoLive,
    Silence { seconds: u64 },
    Rescue(Rescue),
}

impl Trigger {
    pub fn label(self) -> String {
        match self {
            Self::Voice => "主播语音".into(),
            Self::EchoLive => "Echo-Live".into(),
            Self::Silence { seconds } => format!("沉默 {seconds} 秒"),
            Self::Rescue(rescue) => format!("手动救场 · {}", rescue.label()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub audience_id: String,
    pub audience_name: String,
    pub group_name: String,
    pub style: Vec<String>,
    /// 这位观众的背景说明，来自观众组或观众画像。
    pub background: String,
    pub instructions: Option<String>,
    pub memory_scope: MemoryScope,
    /// 来自观众画像的熟客。
    pub remembered: bool,
    pub kind: InteractionKind,
    pub reaction: Reaction,
    pub intensity: u8,
    /// 围绕当前话题卡。
    pub on_topic: bool,
}

struct Audience<'a> {
    id: String,
    name: String,
    group: Option<&'a AudienceGroup>,
    style: Vec<String>,
    background: String,
    activity: Level,
    spending: Level,
    relationship: Relationship,
}

impl Audience<'_> {
    fn remembered(&self) -> bool {
        self.group.is_none()
    }

    fn weight(&self, trigger: Trigger) -> f64 {
        let activity = match self.activity {
            Level::High => 6.0,
            Level::Medium => 3.0,
            Level::Low => 1.0,
        };
        let relationship = match self.relationship {
            Relationship::Core => 4.0,
            Relationship::Regular => 2.0,
            Relationship::New => 1.0,
        };
        let Some(group) = self.group else {
            return activity + relationship + 4.0;
        };
        // 组内成员多，按组的频率整体缩放；沉默触发时改看冷场积极度。
        let rate = match trigger {
            Trigger::Silence { .. } => group.silence_trigger_rate,
            _ => group.frequency,
        };
        (activity + relationship) * f64::from(rate) / 50.0
    }

    fn budget(&self) -> u32 {
        let base = match self.spending {
            Level::High => 6,
            Level::Medium => 3,
            Level::Low => 1,
        };
        base + u32::from(self.remembered())
    }

    fn cooldown_ms(&self, kind: InteractionKind) -> u64 {
        let base = match self.activity {
            Level::High => 6_000,
            Level::Medium => 10_000,
            Level::Low => 15_000,
        };
        base + if kind == InteractionKind::Danmaku {
            0
        } else {
            30_000
        }
    }
}

pub struct PlanInput<'a> {
    pub config: &'a LiveAssistConfig,
    pub memory: &'a MemoryStoreSnapshot,
    pub trigger: Trigger,
    /// 最近一句主播输入。
    pub latest: &'a str,
    pub recent_events: usize,
    pub topic: Option<&'a TopicCard>,
    pub limit: usize,
    pub now: u64,
}

pub struct Plan {
    pub rhythm: Rhythm,
    pub intents: Vec<Intent>,
}

/// 跨轮次的冷却和花费预算；每场直播新建一个。
#[derive(Default)]
pub struct Planner {
    cooldown_until: HashMap<String, u64>,
    spent: HashMap<String, u32>,
    last_special_at: HashMap<InteractionKind, u64>,
    round: u64,
}

impl Planner {
    pub fn plan(&mut self, input: &PlanInput) -> Plan {
        self.round += 1;
        let rhythm = match input.trigger {
            Trigger::Silence { .. } => Rhythm::Cold,
            _ => infer_rhythm(input.latest, input.recent_events),
        };
        let audiences = audiences(input);
        let mut rng = Rng::new(&format!("{}:{}:{}", self.round, input.now, input.latest));
        let target = target_count(rhythm, input.trigger).min(input.limit);
        let mut intents: Vec<Intent> = Vec::new();

        for _ in 0..target * 8 {
            if intents.len() >= target {
                break;
            }
            let available = |audience: &Audience| {
                self.cooldown_until.get(&audience.id).copied().unwrap_or(0) <= input.now
                    && !intents
                        .iter()
                        .any(|intent| intent.audience_id == audience.id)
            };
            let Some(index) = rng.weighted(
                audiences
                    .iter()
                    .map(|audience| {
                        if available(audience) {
                            audience.weight(input.trigger)
                        } else {
                            0.0
                        }
                    })
                    .collect::<Vec<_>>()
                    .into_iter(),
            ) else {
                break;
            };
            let audience = &audiences[index];
            let kind = match input.trigger {
                Trigger::Rescue(_) | Trigger::Silence { .. } => InteractionKind::Danmaku,
                _ => choose_kind(audience, rhythm, input.config.safety.channels, &mut rng),
            };
            if !self.reserve_budget(audience, kind, input.now) {
                continue;
            }
            let reaction = match input.trigger {
                Trigger::Rescue(rescue) => rescue.reaction(),
                _ => choose_reaction(audience, kind, rhythm, &mut rng),
            };
            let topic_rate = audience.group.map_or(20, |group| group.topic_rate);
            self.cooldown_until
                .insert(audience.id.clone(), input.now + audience.cooldown_ms(kind));
            intents.push(Intent {
                audience_id: audience.id.clone(),
                audience_name: audience.name.clone(),
                group_name: audience
                    .group
                    .map_or_else(|| "熟客".into(), |group| group.name.clone()),
                style: audience.style.clone(),
                background: audience.background.clone(),
                instructions: audience
                    .group
                    .and_then(|group| group.advanced_prompt.clone())
                    .filter(|prompt| !prompt.trim().is_empty()),
                memory_scope: audience
                    .group
                    .map_or(MemoryScope::HostProfile, |group| group.memory_scope),
                remembered: audience.remembered(),
                kind,
                reaction,
                intensity: choose_intensity(audience, kind, rhythm, &mut rng),
                on_topic: input.topic.is_some()
                    && kind == InteractionKind::Danmaku
                    && rng.chance(f64::from(topic_rate) / 100.0),
            });
        }
        Plan { rhythm, intents }
    }

    fn reserve_budget(&mut self, audience: &Audience, kind: InteractionKind, now: u64) -> bool {
        let (gap, cost) = match kind {
            InteractionKind::Danmaku => return true,
            InteractionKind::Gift => (25_000, 1),
            InteractionKind::SuperChat => (45_000, 2),
            InteractionKind::Membership => (90_000, 3),
        };
        let recently = self
            .last_special_at
            .get(&kind)
            .is_some_and(|last| last + gap > now);
        let spent = self.spent.entry(audience.id.clone()).or_default();
        if recently || *spent + cost > audience.budget() {
            return false;
        }
        *spent += cost;
        self.last_special_at.insert(kind, now);
        true
    }
}

/// 当前该用哪个阶段的话题卡。
pub fn topic_stage(rhythm: Rhythm, elapsed_ms: u64) -> TopicStage {
    match rhythm {
        Rhythm::Closing => TopicStage::Closing,
        Rhythm::Peak => TopicStage::Peak,
        _ if elapsed_ms < 3 * 60_000 => TopicStage::Opening,
        Rhythm::Cold => TopicStage::Cold,
        Rhythm::Steady => TopicStage::Middle,
    }
}

pub fn infer_rhythm(latest: &str, recent_events: usize) -> Rhythm {
    let has = |words: &[&str]| words.iter().any(|word| latest.contains(word));
    if has(&["下播", "最后", "收尾", "总结", "复盘"]) {
        Rhythm::Closing
    } else if has(&["高能", "关键", "隐藏", "翻车", "赢", "爆", "冲", "破防"]) {
        Rhythm::Peak
    } else if recent_events >= 2 || latest.chars().count() >= 24 {
        Rhythm::Steady
    } else {
        Rhythm::Cold
    }
}

fn target_count(rhythm: Rhythm, trigger: Trigger) -> usize {
    match (trigger, rhythm) {
        (Trigger::Silence { .. } | Trigger::Rescue(_), _) | (_, Rhythm::Cold) => 1,
        (_, Rhythm::Peak) => 4,
        (_, Rhythm::Steady | Rhythm::Closing) => 2,
    }
}

fn audiences<'a>(input: &'a PlanInput) -> Vec<Audience<'a>> {
    let passerby_only = input.trigger == Trigger::Rescue(Rescue::Passerby);
    let mut audiences: Vec<Audience> = Vec::new();
    if !passerby_only {
        audiences.extend(input.memory.audience_profiles.iter().map(|profile| {
            Audience {
                id: profile.id.clone(),
                name: profile.name.clone(),
                group: None,
                style: vec![profile.language_style.clone()],
                background: std::iter::once(profile.summary.as_str())
                    .chain(
                        profile
                            .memories
                            .iter()
                            .take(2)
                            .map(|memory| memory.summary.as_str()),
                    )
                    .filter(|part| !part.is_empty())
                    .collect::<Vec<_>>()
                    .join("；"),
                activity: profile.activity_level,
                spending: profile.spending_tier,
                relationship: profile.relationship,
            }
        }));
    }
    for (group_index, group) in input.config.active_groups().enumerate() {
        audiences.extend((0..MEMBERS_PER_GROUP).map(|member| {
            let background = if passerby_only {
                "第一次进直播间的路人，不了解前情。".to_string()
            } else {
                group.use_case.clone()
            };
            Audience {
                id: format!("{}#{member}", group.id),
                name: member_name(group_index * MEMBERS_PER_GROUP + member),
                group: Some(group),
                style: group
                    .language_styles
                    .iter()
                    .chain(std::iter::once(&group.average_length))
                    .chain(&group.boundary_rules)
                    .filter(|part| !part.is_empty())
                    .cloned()
                    .collect(),
                background,
                activity: match member {
                    0 => Level::High,
                    1 | 2 => Level::Medium,
                    _ => Level::Low,
                },
                spending: match member {
                    0 => Level::High,
                    3 | 6 => Level::Medium,
                    _ => Level::Low,
                },
                relationship: match group.memory_scope {
                    MemoryScope::CurrentSessionOnly => Relationship::New,
                    _ => Relationship::Regular,
                },
            }
        }));
    }
    audiences
}

/// 稳定且不重复的昵称：8 × 24 种组合。
fn member_name(index: usize) -> String {
    const HEADS: [&str; 8] = [
        "星河", "南栀", "白塔", "小满", "青柚", "渡口", "夏眠", "空山",
    ];
    const TAILS: [&str; 24] = [
        "",
        "不加糖",
        "在路上",
        "_07",
        "想睡觉",
        "同学",
        "3号机",
        "爱吃鱼",
        "本人",
        "慢半拍",
        "0921",
        "路过",
        "打酱油",
        "的猫",
        "没电了",
        "加冰",
        "77",
        "晚点到",
        "不熬夜",
        "听雨",
        "看戏中",
        "_ovo",
        "小号",
        "要早起",
    ];
    // 24 = 8 × 3，步长取 9 与 24 不同余，保证同一轮头像名不会成串出现。
    let head = index % HEADS.len();
    let tail = (index / HEADS.len() + head * 3 + 1) % TAILS.len();
    let name = format!("{}{}", HEADS[head], TAILS[tail]);
    if index < HEADS.len() * TAILS.len() {
        name
    } else {
        format!("{name}{index}")
    }
}

fn choose_kind(
    audience: &Audience,
    rhythm: Rhythm,
    channels: Channels,
    rng: &mut Rng,
) -> InteractionKind {
    let roll = rng.next();
    let boost = match audience.spending {
        Level::High => 0.06,
        Level::Medium => 0.03,
        Level::Low => 0.0,
    };
    let kind = match rhythm {
        Rhythm::Peak if roll < 0.04 + boost => InteractionKind::SuperChat,
        Rhythm::Peak | Rhythm::Steady if roll < 0.10 + boost => InteractionKind::Gift,
        Rhythm::Closing if audience.relationship != Relationship::New && roll < 0.03 + boost => {
            InteractionKind::Membership
        }
        _ => InteractionKind::Danmaku,
    };
    if channels.allows(kind) {
        kind
    } else {
        InteractionKind::Danmaku
    }
}

fn choose_reaction(
    audience: &Audience,
    kind: InteractionKind,
    rhythm: Rhythm,
    rng: &mut Rng,
) -> Reaction {
    match kind {
        InteractionKind::Gift => return Reaction::Spending,
        InteractionKind::Membership => return Reaction::MembershipEntry,
        InteractionKind::SuperChat => {
            return if rng.chance(0.55) {
                Reaction::Advice
            } else {
                Reaction::Support
            };
        }
        InteractionKind::Danmaku => {}
    }
    let (question, praise, meme, roast) = audience.group.map_or((35, 35, 25, 10), |group| {
        (
            group.question_rate,
            group.praise_rate,
            group.meme_rate,
            group.roast_rate,
        )
    });
    // 观众组比例是基准，节奏只做倾斜：冷场多问，高潮多捧和接梗，收尾多附和。
    let (cold, peak, closing) = (
        rhythm == Rhythm::Cold,
        rhythm == Rhythm::Peak,
        rhythm == Rhythm::Closing,
    );
    let tilt = |on: bool| if on { 1.8 } else { 1.0 };
    let options = [
        (
            Reaction::Question,
            f64::from(question) * tilt(cold) * if closing { 0.5 } else { 1.0 },
        ),
        (Reaction::Support, f64::from(praise) * tilt(peak || closing)),
        (Reaction::Joke, f64::from(meme) * tilt(peak)),
        (Reaction::Roast, f64::from(roast)),
        (Reaction::Agreement, 15.0 * tilt(closing)),
        (Reaction::Advice, 10.0),
    ];
    rng.weighted(options.iter().map(|(_, weight)| *weight))
        .map_or(Reaction::Agreement, |index| options[index].0)
}

fn choose_intensity(
    audience: &Audience,
    kind: InteractionKind,
    rhythm: Rhythm,
    rng: &mut Rng,
) -> u8 {
    let base = match kind {
        InteractionKind::Danmaku => 2,
        InteractionKind::Gift => 3,
        _ => 4,
    };
    let rhythm = match rhythm {
        Rhythm::Peak => 1,
        Rhythm::Cold => -1,
        _ => 0,
    };
    let close = i32::from(audience.remembered() || audience.relationship == Relationship::Core);
    (base + rhythm + close + i32::from(rng.chance(0.5))).clamp(1, 5) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::memory::empty_memory;
    use std::collections::HashSet;

    fn input<'a>(
        config: &'a LiveAssistConfig,
        memory: &'a MemoryStoreSnapshot,
        trigger: Trigger,
        latest: &'a str,
        now: u64,
    ) -> PlanInput<'a> {
        PlanInput {
            config,
            memory,
            trigger,
            latest,
            recent_events: 3,
            topic: None,
            limit: 10,
            now,
        }
    }

    #[test]
    fn rhythm_follows_the_latest_line() {
        assert_eq!(infer_rhythm("这波翻车了", 1), Rhythm::Peak);
        assert_eq!(infer_rhythm("准备下播", 9), Rhythm::Closing);
        assert_eq!(infer_rhythm("嗯", 1), Rhythm::Cold);
        assert_eq!(infer_rhythm("嗯", 2), Rhythm::Steady);
    }

    #[test]
    fn peak_plans_more_and_respects_the_limit() {
        let (config, memory) = (default_config(), empty_memory());
        let mut request = input(&config, &memory, Trigger::Voice, "关键时刻", 1_000);
        assert_eq!(Planner::default().plan(&request).intents.len(), 4);
        request.limit = 1;
        assert_eq!(Planner::default().plan(&request).intents.len(), 1);
        request.limit = 0;
        assert!(Planner::default().plan(&request).intents.is_empty());
    }

    #[test]
    fn audience_does_not_repeat_during_cooldown() {
        let (config, memory) = (default_config(), empty_memory());
        let mut planner = Planner::default();
        let mut seen = HashSet::new();
        for step in 0..4 {
            let request = input(&config, &memory, Trigger::Voice, "关键时刻", 1_000 + step);
            for intent in planner.plan(&request).intents {
                assert!(seen.insert(intent.audience_id));
            }
        }
    }

    #[test]
    fn disabled_channels_never_appear_and_spending_is_spaced() {
        let mut config = default_config();
        config.safety.channels = Channels {
            gift: true,
            super_chat: false,
            membership: false,
        };
        let memory = empty_memory();
        let mut planner = Planner::default();
        let mut gifts = Vec::new();
        for step in 0..400 {
            let now = step * 5_000;
            let plan = planner.plan(&input(&config, &memory, Trigger::Voice, "关键时刻", now));
            for intent in plan.intents {
                assert!(!matches!(
                    intent.kind,
                    InteractionKind::SuperChat | InteractionKind::Membership
                ));
                if intent.kind == InteractionKind::Gift {
                    gifts.push(now);
                }
            }
        }
        assert!(gifts.len() > 1);
        assert!(gifts.windows(2).all(|pair| pair[1] - pair[0] >= 25_000));
    }

    #[test]
    fn group_rates_shape_reactions() {
        let mut config = default_config();
        for group in &mut config.audience_groups {
            group.question_rate = 100;
            group.praise_rate = 0;
            group.meme_rate = 0;
            group.roast_rate = 0;
        }
        config.safety.channels = Channels {
            gift: false,
            super_chat: false,
            membership: false,
        };
        let memory = empty_memory();
        let mut planner = Planner::default();
        let reactions: Vec<_> = (0..60)
            .flat_map(|step| {
                planner
                    .plan(&input(
                        &config,
                        &memory,
                        Trigger::Voice,
                        "聊聊天",
                        step * 20_000,
                    ))
                    .intents
            })
            .map(|intent| intent.reaction)
            .collect();
        let questions = reactions
            .iter()
            .filter(|r| **r == Reaction::Question)
            .count();
        assert!(questions * 2 > reactions.len());
        assert!(!reactions.contains(&Reaction::Roast));
    }

    #[test]
    fn only_groups_in_the_plan_take_part() {
        let mut config = default_config();
        config.plans[0].audience_group_ids = vec!["group-passerby".into()];
        let memory = empty_memory();
        let plan = Planner::default().plan(&input(&config, &memory, Trigger::Voice, "关键", 0));
        assert!(
            plan.intents
                .iter()
                .all(|intent| intent.group_name == "路人组")
        );

        config.plans[0].audience_group_ids.clear();
        let plan = Planner::default().plan(&input(&config, &memory, Trigger::Voice, "关键", 0));
        assert!(plan.intents.is_empty());
    }

    #[test]
    fn rescue_asks_for_one_danmaku_in_the_chosen_direction() {
        let (config, memory) = (default_config(), empty_memory());
        let plan = Planner::default().plan(&input(
            &config,
            &memory,
            Trigger::Rescue(Rescue::Roast),
            "关键",
            0,
        ));
        assert_eq!(plan.intents.len(), 1);
        assert_eq!(plan.intents[0].reaction, Reaction::Roast);
        assert_eq!(plan.intents[0].kind, InteractionKind::Danmaku);
    }

    #[test]
    fn member_names_are_unique() {
        let names: HashSet<_> = (0..192).map(member_name).collect();
        assert_eq!(names.len(), 192);
    }
}
