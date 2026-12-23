//! 批量生成的提示词与返回解析。一轮编排只请求一次模型。

use crate::config::{LiveAssistConfig, MemoryScope, TopicCard};
use crate::context::{ContextEvent, ContextSourceKind};
use crate::local;
use crate::memory::MemoryStoreSnapshot;
use crate::planner::Intent;
use crate::safety;
use serde_json::{Value, json};

const CONTEXT_LINES: usize = 6;
const RECENT_OUTPUT: usize = 8;

pub struct PromptInput<'a> {
    pub config: &'a LiveAssistConfig,
    pub memory: &'a MemoryStoreSnapshot,
    /// 新的在前。
    pub events: &'a [ContextEvent],
    pub intents: &'a [Intent],
    pub topic: Option<&'a TopicCard>,
    /// 最近上屏或待审的内容，避免重复。
    pub recent: Vec<&'a str>,
    /// 操作者忽略过的内容，新的在前。
    pub dismissed: Vec<&'a str>,
    pub trigger: String,
}

pub fn build(input: &PromptInput) -> String {
    let config = input.config;
    let plan = config.current_plan();
    let memory = input.memory;
    let host = &memory.host_profile;
    let scoped = |scope| {
        input
            .intents
            .iter()
            .any(|intent| intent.memory_scope == scope)
    };

    let context: Vec<_> = input
        .events
        .iter()
        .take(CONTEXT_LINES)
        .rev()
        .map(|event| {
            let source = match event.source {
                ContextSourceKind::Voice => "主播语音",
                ContextSourceKind::EchoLive => "Echo-Live",
                ContextSourceKind::Vision => "视觉上下文",
            };
            format!("{source}：{}", event.summary)
        })
        .collect();

    let mut knowledge = json!({
        "长期互动事实": summaries(memory.long_term_facts.iter().map(|fact| &fact.summary), 5),
    });
    if scoped(MemoryScope::HostProfile) {
        knowledge["了解主播"] = json!({
            "名字": host.streamer_name,
            "人设": host.persona_summary,
            "说话风格": host.language_style,
            "常聊": host.stable_topics,
            "补充": summaries(host.memories.iter().map(|memory| &memory.summary), 5),
        });
    }
    if scoped(MemoryScope::RoomMemes) {
        knowledge["熟悉房间梗"] = json!({
            "房间梗": config.meme_library.room_memes,
            "主播口头禅": config.meme_library.catchphrases,
            "粉丝称呼": config.meme_library.fan_names,
        });
    }
    if scoped(MemoryScope::LastSession) {
        knowledge["看过上一场"] = json!(
            memory
                .session_recaps
                .first()
                .map(|recap| recap.summary.as_str())
        );
    }

    let rules: Vec<_> = config
        .safety
        .basic_rules
        .iter()
        .filter(|rule| rule.enabled)
        .map(|rule| rule.label.as_str())
        .collect();

    json!({
        "task": "为单个直播间生成一批模拟观众互动，像真实直播弹幕一样口语、简短，回应主播刚说的内容。",
        "output": "只输出 JSON 对象 {\"items\":[{\"audienceId\":\"\",\"content\":\"\"}]}，每个 intent 对应一项",
        "constraints": [
            "content 只写观众发出的文字，不带昵称、引号或解释",
            "弹幕不超过 20 字，SC 不超过 40 字",
            "不得新增观众；每位观众只能使用自己 knows 范围内的 knowledge，以及长期互动事实",
            "onTopic 为 true 的围绕 topic，其余回应 context",
            "不要与 recentOutput 重复或近似",
            "dismissed 是操作者否决过的内容，不要再写同样或类似的",
        ],
        "rules": rules,
        "bannedPhrases": safety::banned_phrases(config, host),
        "stream": {
            "类型": plan.stream_type,
            "标题": plan.title,
            "主题": plan.theme,
            "主播状态": plan.host_state,
            "希望聊到": plan.focus_topics,
            "开场": config.outline.opening,
            "主要内容": config.outline.main_content,
            "互动点": config.outline.interaction_points,
            "收尾": config.outline.closing,
        },
        "topic": input.topic.map(|topic| json!({
            "标题": topic.title,
            "参考弹幕": topic.recommended_danmaku,
        })),
        "knowledge": knowledge,
        "trigger": input.trigger,
        "context": context,
        "recentOutput": input.recent.iter().take(RECENT_OUTPUT).collect::<Vec<_>>(),
        "dismissed": input.dismissed.iter().take(RECENT_OUTPUT).collect::<Vec<_>>(),
        "intents": input.intents.iter().map(|intent| json!({
            "audienceId": intent.audience_id,
            "type": intent.kind,
            "reaction": intent.reaction.label(),
            "intensity": intent.intensity,
            "background": intent.background,
            "style": intent.style,
            "instructions": intent.instructions,
            "knows": intent.memory_scope.label(),
            "onTopic": intent.on_topic,
        })).collect::<Vec<_>>(),
    })
    .to_string()
}

fn summaries<'a>(items: impl Iterator<Item = &'a String>, limit: usize) -> Vec<&'a str> {
    items.take(limit).map(String::as_str).collect()
}

#[derive(Debug, Clone, PartialEq)]
pub struct Generated {
    pub intent: Intent,
    pub content: String,
    pub amount: Option<String>,
}

/// 逐项对照意图解析；多余或无效的条目丢弃，一条可用的都没有才算失败。
pub fn parse(raw: &str, intents: &[Intent]) -> Result<Vec<Generated>, String> {
    let value: Value = serde_json::from_str(strip_fence(raw))
        .map_err(|error| format!("模型返回的不是合法 JSON：{error}"))?;
    let items = value
        .as_array()
        .or_else(|| value["items"].as_array())
        .ok_or("模型返回缺少 items 数组")?;

    let mut waiting: Vec<&Intent> = intents.iter().collect();
    let mut generated = Vec::new();
    for item in items {
        let content = item["content"].as_str().map(str::trim).unwrap_or_default();
        let position = waiting
            .iter()
            .position(|intent| item["audienceId"].as_str() == Some(&intent.audience_id));
        let (Some(position), false) = (position, content.is_empty()) else {
            continue;
        };
        let intent = waiting.remove(position).clone();
        generated.push(Generated {
            content: content.to_string(),
            amount: local::amount(&intent),
            intent,
        });
    }
    if generated.is_empty() {
        return Err("模型返回里没有可用的互动".into());
    }
    Ok(generated)
}

fn strip_fence(raw: &str) -> &str {
    let raw = raw.trim();
    raw.strip_prefix("```json")
        .or_else(|| raw.strip_prefix("```"))
        .and_then(|inner| inner.strip_suffix("```"))
        .map_or(raw, str::trim)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;
    use crate::memory::{MemoryLayer, MemoryRecord, empty_memory};
    use crate::planner::{InteractionKind, Reaction};

    fn intent(id: &str, scope: MemoryScope) -> Intent {
        Intent {
            audience_id: id.into(),
            audience_name: "小满".into(),
            group_name: "捧哏组".into(),
            style: vec!["弹幕腔".into()],
            background: "接话".into(),
            instructions: Some("多用反问".into()),
            memory_scope: scope,
            remembered: false,
            kind: InteractionKind::Danmaku,
            reaction: Reaction::Question,
            intensity: 2,
            on_topic: true,
        }
    }

    fn prompt(
        config: &LiveAssistConfig,
        memory: &MemoryStoreSnapshot,
        intents: &[Intent],
    ) -> String {
        build(&PromptInput {
            config,
            memory,
            events: &[],
            intents,
            topic: config.topic_cards.first(),
            recent: vec!["刚说过的话"],
            dismissed: vec![],
            trigger: "主播语音".into(),
        })
    }

    #[test]
    fn preparation_reaches_the_prompt() {
        let mut config = default_config();
        config.plans[0].theme = "解谜通关".into();
        config.plans[0].banned_topics = vec!["剧透".into()];
        config.meme_library.room_memes = vec!["门在哪".into()];
        config.safety.basic_rules[0].enabled = false;
        let raw = prompt(
            &config,
            &empty_memory(),
            &[intent("a", MemoryScope::RoomMemes)],
        );
        for expected in [
            "解谜通关",
            "剧透",
            "门在哪",
            "多用反问",
            "今天播什么",
            "刚说过的话",
            "禁止引战",
        ] {
            assert!(raw.contains(expected), "{expected}");
        }
        assert!(!raw.contains("禁止攻击主播"));
    }

    #[test]
    fn memory_is_limited_to_the_scopes_in_use() {
        let config = default_config();
        let mut memory = empty_memory();
        memory.host_profile.persona_summary = "怕鬼".into();
        memory.host_profile.memories.push(MemoryRecord {
            id: "1".into(),
            layer: MemoryLayer::HostProfile,
            summary: "左撇子".into(),
            updated_at: String::new(),
            audience_id: None,
            evidence: vec![],
        });
        let outsider = prompt(
            &config,
            &memory,
            &[intent("a", MemoryScope::CurrentSessionOnly)],
        );
        assert!(!outsider.contains("怕鬼") && !outsider.contains("左撇子"));
        let regular = prompt(&config, &memory, &[intent("a", MemoryScope::HostProfile)]);
        assert!(regular.contains("怕鬼") && regular.contains("左撇子"));
    }

    #[test]
    fn parse_keeps_usable_items_only() {
        let intents = [
            intent("a", MemoryScope::RoomMemes),
            intent("b", MemoryScope::RoomMemes),
        ];
        let raw = "```json\n{\"items\":[{\"audienceId\":\"x\",\"content\":\"外人\"},{\"audienceId\":\"a\",\"content\":\" 好耶 \"},{\"audienceId\":\"a\",\"content\":\"第二条\"},{\"audienceId\":\"b\",\"content\":\"\"}]}\n```";
        let items = parse(raw, &intents).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].content, "好耶");
    }

    #[test]
    fn parse_reports_unusable_results() {
        let intents = [intent("a", MemoryScope::RoomMemes)];
        assert!(parse("不是 JSON", &intents).is_err());
        assert!(parse("{\"text\":1}", &intents).is_err());
        assert!(parse("{\"items\":[]}", &intents).is_err());
    }
}
