use crate::echo_live::DEFAULT_URL;
use crate::transcript::InteractionKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LiveAssistConfig {
    pub current_plan_id: String,
    pub plans: Vec<LivePlan>,
    pub audience_groups: Vec<AudienceGroup>,
    pub topic_cards: Vec<TopicCard>,
    pub meme_library: MemeLibrary,
    pub safety: SafetyConfig,
    /// 旧版所有方案共用一份大纲；只读，归一化时分给还没有大纲的方案。
    #[serde(default, skip_serializing)]
    outline: StreamOutline,
    /// 旧版把互动记录混存在配置里；只读，由 [`Self::normalize`] 取走。
    #[serde(default, skip_serializing)]
    generation_records: Vec<Value>,
}

/// 一场直播的准备内容。用哪些观众组和话题只由这里的两个 id 列表决定。
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct LivePlan {
    pub id: String,
    pub title: String,
    pub stream_type: String,
    pub theme: String,
    pub host_state: String,
    pub focus_topics: Vec<String>,
    pub banned_topics: Vec<String>,
    pub audience_group_ids: Vec<String>,
    pub topic_card_ids: Vec<String>,
    pub outline: StreamOutline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AudienceGroup {
    pub id: String,
    pub name: String,
    pub use_case: String,
    pub frequency: u8,
    pub average_length: String,
    pub question_rate: u8,
    pub praise_rate: u8,
    pub meme_rate: u8,
    pub roast_rate: u8,
    pub silence_trigger_rate: u8,
    pub language_styles: Vec<String>,
    pub boundary_rules: Vec<String>,
    pub memory_scope: MemoryScope,
    #[serde(default)]
    pub advanced_prompt: Option<String>,
    /// 旧版的独立开关，与方案勾选重叠；归一化后恒为 `true`，不再写出。
    #[serde(default = "enabled", skip_serializing)]
    enabled: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MemoryScope {
    HostProfile,
    RoomMemes,
    LastSession,
    CurrentSessionOnly,
}

impl MemoryScope {
    pub const ALL: [Self; 4] = [
        Self::HostProfile,
        Self::RoomMemes,
        Self::LastSession,
        Self::CurrentSessionOnly,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::HostProfile => "了解主播",
            Self::RoomMemes => "熟悉房间梗",
            Self::LastSession => "看过上一场",
            Self::CurrentSessionOnly => "只知道本场",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct StreamOutline {
    pub opening: String,
    pub main_content: String,
    pub interaction_points: Vec<String>,
    pub closing: String,
    pub forbidden_detours: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TopicCard {
    pub id: String,
    pub title: String,
    pub stage: TopicStage,
    /// 观众可能会问的话。
    pub recommended_danmaku: Vec<String>,
    /// 主播怎么开头。
    pub host_talking_point: String,
    /// 故事要点，按讲的顺序。
    #[serde(default)]
    pub story_points: Vec<String>,
    /// 可以抛给观众的问题。
    #[serde(default)]
    pub questions: Vec<String>,
    /// 适合从哪些内容转过来。
    #[serde(default)]
    pub leads: Vec<String>,
    pub unsuitable_content: Vec<String>,
    /// 同 [`AudienceGroup::enabled`]。
    #[serde(default = "enabled", skip_serializing)]
    enabled: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TopicStage {
    Opening,
    Middle,
    Cold,
    Peak,
    Closing,
}

impl TopicStage {
    pub const ALL: [Self; 5] = [
        Self::Opening,
        Self::Middle,
        Self::Cold,
        Self::Peak,
        Self::Closing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "开场",
            Self::Middle => "中段",
            Self::Cold => "冷场",
            Self::Peak => "高潮",
            Self::Closing => "收尾",
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct MemeLibrary {
    pub room_memes: Vec<String>,
    pub catchphrases: Vec<String>,
    pub fan_names: Vec<String>,
    pub disabled_memes: Vec<String>,
    /// 旧版的“近期 / 过期”两档没有行为；归一化时并入房间梗 / 禁用梗。
    #[serde(skip_serializing)]
    recent_memes: Vec<String>,
    #[serde(skip_serializing)]
    expired_memes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SafetyConfig {
    pub basic_rules: Vec<Toggle>,
    pub quality_filters: Vec<Toggle>,
    pub max_generated_per_minute: u8,
    /// 主播安静多少秒后，观众可以自己开口；0 表示一直等主播。
    #[serde(default = "default_silence_seconds")]
    pub silence_trigger_seconds: u16,
    #[serde(default)]
    pub channels: Channels,
}

/// 练习时观众可以有的非弹幕互动。弹幕始终允许。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct Channels {
    pub gift: bool,
    pub super_chat: bool,
    pub membership: bool,
}

impl Default for Channels {
    fn default() -> Self {
        Self {
            gift: true,
            super_chat: false,
            membership: true,
        }
    }
}

impl Channels {
    pub fn allows(self, kind: InteractionKind) -> bool {
        match kind {
            InteractionKind::Danmaku => true,
            InteractionKind::Gift => self.gift,
            InteractionKind::SuperChat => self.super_chat,
            InteractionKind::Membership => self.membership,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Toggle {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Appearance {
    #[default]
    Dark,
    Light,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub appearance: Appearance,
    pub echo_live_url: String,
    pub echo_live_auto_connect: bool,
    /// 练习和直播时用麦克风听主播说话；没有下载识别模型时不生效。
    pub voice_input: bool,
    /// 麦克风名称，空为系统默认。
    pub microphone: String,
    /// 练习时也显示提词板。
    pub prompter_in_practice: bool,
    pub always_on_top: bool,
    /// 其他窗口在前面时也响应快捷键。
    pub global_hotkeys: bool,
    /// 定时截取主屏幕，交给模型概括成视觉上下文。
    pub screen_context: bool,
    /// 启动时检查新版本。
    pub check_updates: bool,
    /// 不再显示首次使用引导。
    pub guide_dismissed: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            appearance: Appearance::Dark,
            echo_live_url: DEFAULT_URL.to_string(),
            echo_live_auto_connect: false,
            voice_input: true,
            microphone: String::new(),
            prompter_in_practice: false,
            always_on_top: false,
            global_hotkeys: false,
            screen_context: false,
            check_updates: true,
            guide_dismissed: false,
        }
    }
}

fn enabled() -> bool {
    true
}

fn default_silence_seconds() -> u16 {
    45
}

impl LiveAssistConfig {
    /// 保证引用有效、数值在界内，并吸收旧版字段。返回旧版混存的互动记录。
    pub fn normalize(&mut self) -> Vec<Value> {
        let defaults = default_config();
        if self.plans.is_empty() {
            self.plans = defaults.plans;
        }
        if self.audience_groups.is_empty() {
            self.audience_groups = defaults.audience_groups;
        }
        if !self
            .plans
            .iter()
            .any(|plan| plan.id == self.current_plan_id)
        {
            self.current_plan_id = self.plans[0].id.clone();
        }

        let groups: Vec<&str> = self
            .audience_groups
            .iter()
            .filter(|group| group.enabled)
            .map(|group| group.id.as_str())
            .collect();
        let topics: Vec<&str> = self
            .topic_cards
            .iter()
            .filter(|topic| topic.enabled)
            .map(|topic| topic.id.as_str())
            .collect();
        let shared_outline = std::mem::take(&mut self.outline);
        for plan in &mut self.plans {
            if plan.outline == StreamOutline::default() {
                plan.outline = shared_outline.clone();
            }
            plan.audience_group_ids
                .retain(|id| groups.contains(&id.as_str()));
            plan.topic_card_ids
                .retain(|id| topics.contains(&id.as_str()));
        }
        self.audience_groups
            .iter_mut()
            .for_each(|group| group.enabled = true);
        self.topic_cards
            .iter_mut()
            .for_each(|topic| topic.enabled = true);

        let memes = &mut self.meme_library;
        for (from, to) in [
            (&mut memes.recent_memes, &mut memes.room_memes),
            (&mut memes.expired_memes, &mut memes.disabled_memes),
        ] {
            for meme in from.drain(..) {
                if !to.contains(&meme) {
                    to.push(meme);
                }
            }
        }

        let safety = &mut self.safety;
        safety.max_generated_per_minute = safety.max_generated_per_minute.clamp(1, 30);
        if safety.silence_trigger_seconds != 0 {
            safety.silence_trigger_seconds = safety.silence_trigger_seconds.clamp(15, 300);
        }
        align_toggles(&mut safety.basic_rules, defaults.safety.basic_rules);
        align_toggles(&mut safety.quality_filters, defaults.safety.quality_filters);

        std::mem::take(&mut self.generation_records)
    }

    pub fn current_plan(&self) -> &LivePlan {
        self.plans
            .iter()
            .find(|plan| plan.id == self.current_plan_id)
            .unwrap_or(&self.plans[0])
    }

    pub fn active_groups(&self) -> impl Iterator<Item = &AudienceGroup> {
        let ids = &self.current_plan().audience_group_ids;
        self.audience_groups
            .iter()
            .filter(move |group| ids.contains(&group.id))
    }

    pub fn active_topics(&self) -> impl Iterator<Item = &TopicCard> {
        let ids = &self.current_plan().topic_card_ids;
        self.topic_cards
            .iter()
            .filter(move |topic| ids.contains(&topic.id))
    }

    /// 观众和提词都不能出现的词：方案禁聊、大纲禁止跑偏、禁用梗、话题不宜内容。
    pub fn banned_phrases(&self) -> Vec<&str> {
        let plan = self.current_plan();
        plan.banned_topics
            .iter()
            .chain(&plan.outline.forbidden_detours)
            .chain(&self.meme_library.disabled_memes)
            .chain(
                self.active_topics()
                    .flat_map(|topic| &topic.unsuitable_content),
            )
            .map(|phrase| phrase.trim())
            .filter(|phrase| !phrase.is_empty())
            .collect()
    }
}

impl SafetyConfig {
    pub fn filter_enabled(&self, id: &str) -> bool {
        self.quality_filters
            .iter()
            .any(|filter| filter.id == id && filter.enabled)
    }
}

/// 以代码里定义的规则为准，只保留用户的开关状态。
fn align_toggles(current: &mut Vec<Toggle>, mut defaults: Vec<Toggle>) {
    for toggle in &mut defaults {
        if let Some(saved) = current.iter().find(|saved| saved.id == toggle.id) {
            toggle.enabled = saved.enabled;
        }
    }
    *current = defaults;
}

pub fn new_group(id: String) -> AudienceGroup {
    AudienceGroup {
        id,
        name: "新观众组".into(),
        use_case: String::new(),
        frequency: 40,
        average_length: "短句".into(),
        question_rate: 40,
        praise_rate: 30,
        meme_rate: 20,
        roast_rate: 5,
        silence_trigger_rate: 40,
        language_styles: vec!["弹幕腔".into()],
        boundary_rules: vec![],
        memory_scope: MemoryScope::CurrentSessionOnly,
        advanced_prompt: None,
        enabled: true,
    }
}

pub fn new_topic(id: String) -> TopicCard {
    TopicCard {
        id,
        title: "新话题".into(),
        stage: TopicStage::Middle,
        recommended_danmaku: vec![],
        host_talking_point: String::new(),
        story_points: vec![],
        questions: vec![],
        leads: vec![],
        unsuitable_content: vec![],
        enabled: true,
    }
}

pub fn default_config() -> LiveAssistConfig {
    let audience_groups = vec![
        AudienceGroup {
            name: "捧哏组".into(),
            use_case: "接话、缓和气氛、轻量夸赞。".into(),
            frequency: 48,
            question_rate: 35,
            praise_rate: 55,
            meme_rate: 28,
            roast_rate: 8,
            silence_trigger_rate: 50,
            language_styles: strings(["弹幕腔", "克制"]),
            memory_scope: MemoryScope::RoomMemes,
            ..new_group("group-support".into())
        },
        AudienceGroup {
            name: "路人组".into(),
            use_case: "像第一次进直播间，提出基础疑问。".into(),
            frequency: 32,
            average_length: "普通".into(),
            question_rate: 62,
            praise_rate: 20,
            meme_rate: 12,
            roast_rate: 4,
            silence_trigger_rate: 30,
            language_styles: strings(["普通路人", "认真"]),
            ..new_group("group-passerby".into())
        },
        AudienceGroup {
            name: "控场救急组".into(),
            use_case: "主播沉默或话题断掉时补一个轻量问题。".into(),
            frequency: 26,
            question_rate: 70,
            praise_rate: 18,
            meme_rate: 18,
            silence_trigger_rate: 82,
            language_styles: strings(["克制", "熟人"]),
            memory_scope: MemoryScope::LastSession,
            ..new_group("group-rescue".into())
        },
    ];
    let topic_cards = vec![
        TopicCard {
            title: "今天播什么".into(),
            stage: TopicStage::Opening,
            recommended_danmaku: strings(["今天打算播什么？", "刚来，今天是什么安排"]),
            host_talking_point: "先说今天的安排和大概播多久，再聊一件今天发生的小事。".into(),
            ..new_topic("topic-opening".into())
        },
        TopicCard {
            title: "让弹幕选下一步".into(),
            stage: TopicStage::Middle,
            recommended_danmaku: strings(["要不让弹幕投票？", "想看刚才那个再来一次"]),
            host_talking_point: "给出两个具体选项，让弹幕选一个。".into(),
            ..new_topic("topic-choice".into())
        },
        TopicCard {
            title: "最近的小事".into(),
            stage: TopicStage::Cold,
            recommended_danmaku: strings(["最近有什么好玩的吗", "主播今天吃的什么"]),
            host_talking_point: "讲一件最近吃到、玩到或者看到的东西，结尾反问弹幕。".into(),
            ..new_topic("topic-cold".into())
        },
    ];
    LiveAssistConfig {
        current_plan_id: "plan-chat".into(),
        plans: vec![LivePlan {
            id: "plan-chat".into(),
            title: "日常杂谈".into(),
            stream_type: "杂谈".into(),
            audience_group_ids: audience_groups
                .iter()
                .map(|group| group.id.clone())
                .collect(),
            topic_card_ids: topic_cards.iter().map(|topic| topic.id.clone()).collect(),
            ..LivePlan::default()
        }],
        audience_groups,
        topic_cards,
        outline: StreamOutline::default(),
        meme_library: MemeLibrary::default(),
        safety: SafetyConfig {
            basic_rules: toggles([
                ("no_host_attack", "禁止攻击主播"),
                ("no_viewer_attack", "禁止攻击真实观众"),
                ("no_conflict", "禁止引战"),
                ("no_privacy_guess", "禁止隐私推测"),
                ("no_adult", "禁止成人内容"),
                ("no_paid_impersonation", "禁止在弹幕里假装付费"),
                ("no_real_user_claim", "禁止假装真实用户经历"),
                ("no_purchase_pressure", "禁止诱导消费"),
            ]),
            quality_filters: toggles([
                ("duplicate", "重复过滤"),
                ("similar_sentence", "相似句过滤"),
                ("over_praise", "过度夸奖过滤"),
                ("robot_tone", "机器人腔过滤"),
                ("spam_limit", "刷屏过滤"),
            ]),
            max_generated_per_minute: 8,
            silence_trigger_seconds: default_silence_seconds(),
            channels: Channels::default(),
        },
        generation_records: vec![],
    }
}

fn strings<const N: usize>(values: [&str; N]) -> Vec<String> {
    values.map(String::from).to_vec()
}

fn toggles<const N: usize>(values: [(&str, &str); N]) -> Vec<Toggle> {
    values
        .map(|(id, label)| Toggle {
            id: id.into(),
            label: label.into(),
            enabled: true,
        })
        .to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_already_normalized() {
        let mut config = default_config();
        assert!(config.normalize().is_empty());
        assert_eq!(config, default_config());
    }

    #[test]
    fn dangling_references_are_pruned() {
        let mut config = default_config();
        config.current_plan_id = "missing".into();
        config.audience_groups.remove(0);
        config.topic_cards.clear();
        config.normalize();

        assert_eq!(config.current_plan_id, "plan-chat");
        assert_eq!(config.active_groups().count(), 2);
        assert!(config.plans[0].topic_card_ids.is_empty());
    }

    #[test]
    fn a_shared_outline_moves_into_plans_without_one() {
        let mut config = default_config();
        let written = StreamOutline {
            opening: "自己写的".into(),
            ..StreamOutline::default()
        };
        config.plans.push(LivePlan {
            id: "second".into(),
            outline: written.clone(),
            ..LivePlan::default()
        });
        config.outline.opening = "旧的共用开场".into();
        config.normalize();
        assert_eq!(config.plans[0].outline.opening, "旧的共用开场");
        assert_eq!(config.plans[1].outline, written);

        // 迁移只发生一次：之后清空大纲不会再被填回来。
        config.plans[0].outline = StreamOutline::default();
        config.normalize();
        assert_eq!(config.plans[0].outline, StreamOutline::default());
    }

    #[test]
    fn banned_phrases_follow_the_current_plan() {
        let mut config = default_config();
        config.plans[0].banned_topics = strings(["前司"]);
        config.topic_cards[0].unsuitable_content = strings(["催下播"]);
        assert_eq!(config.banned_phrases(), ["前司", "催下播"]);
        config.plans[0].topic_card_ids.clear();
        assert_eq!(config.banned_phrases(), ["前司"]);
    }
}
