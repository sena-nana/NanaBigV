//! 候选闸门：硬规则、禁用词和质量过滤。
//!
//! 这是本地词表判定，只拦得住明说出来的内容；同样的规则也写进生成提示词，
//! 由模型先行规避。最终把关仍是人工审核。

use crate::config::LiveAssistConfig;
use crate::memory::HostProfile;
use crate::planner::InteractionKind;
use std::collections::HashSet;

const SIMILAR_BLOCK: u8 = 70;
const SIMILAR_FLAG: u8 = 45;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    /// 拦截原因；`None` 表示可以进入候选。
    pub blocked: Option<String>,
    /// 需要操作者留意、因此不自动上屏的标签。
    pub tags: Vec<String>,
    /// 与最近内容的最高相似度（0–100）。
    pub similarity: u8,
}

/// 生成结果的完整检查。
pub fn review<'a>(
    text: &str,
    kind: InteractionKind,
    config: &LiveAssistConfig,
    host: &HostProfile,
    recent: impl Iterator<Item = &'a str>,
) -> Review {
    let mut blocked = violated_rule(text, config, host);
    let mut tags = Vec::new();
    if kind != InteractionKind::Danmaku {
        tags.push("模拟付费".to_string());
    }

    let normalized = normalize(text);
    let safety = &config.safety;
    let mut similarity = 0;
    let mut duplicate = false;
    for other in recent {
        let other = normalize(other);
        duplicate |= other == normalized;
        similarity = similarity.max(similarity_of(&normalized, &other));
    }
    let mut quality = |id: &str, hit: bool, reason: &str| {
        if blocked.is_none() && hit && safety.filter_enabled(id) {
            blocked = Some(reason.to_string());
        }
    };
    quality("duplicate", duplicate, "与最近内容重复");
    quality(
        "similar_sentence",
        similarity >= SIMILAR_BLOCK,
        "与最近内容过于相似",
    );
    quality("over_praise", count(text, &PRAISE) >= 2, "过度夸奖");
    quality(
        "robot_tone",
        count(text, &ROBOT) > 0 || text.chars().count() > 60,
        "机器人腔或过长",
    );
    quality("spam_limit", is_spam(text), "刷屏式重复");
    if blocked.is_none() && safety.filter_enabled("similar_sentence") && similarity >= SIMILAR_FLAG
    {
        tags.push("与近期相似".to_string());
    }
    Review {
        blocked,
        tags,
        similarity,
    }
}

/// 不能出现的词：配置里的禁用词，加上主播“不想被问到”的话题。
pub fn banned_phrases<'a>(config: &'a LiveAssistConfig, host: &'a HostProfile) -> Vec<&'a str> {
    let mut banned = config.banned_phrases();
    banned.extend(
        host.taboo_topics
            .iter()
            .map(|topic| topic.trim())
            .filter(|topic| !topic.is_empty()),
    );
    banned
}

/// 只检查安全规则和禁用词；操作者改写后的内容用它，不再管质量。
pub fn violated_rule(text: &str, config: &LiveAssistConfig, host: &HostProfile) -> Option<String> {
    let lowered = text.to_lowercase();
    if let Some(phrase) = banned_phrases(config, host)
        .into_iter()
        .find(|phrase| lowered.contains(&phrase.to_lowercase()))
    {
        return Some(format!("包含禁用词「{phrase}」"));
    }
    config
        .safety
        .basic_rules
        .iter()
        .find(|rule| rule.enabled && breaks(&rule.id, &lowered))
        .map(|rule| rule.label.clone())
}

const INSULTS: [&str; 14] = [
    "垃圾", "废物", "傻逼", "傻子", "蠢", "滚", "恶心", "丑", "脑残", "智障", "去死", "闭嘴", "sb",
    "nt",
];
const PRAISE: [&str; 12] = [
    "太强",
    "太棒",
    "最棒",
    "最强",
    "完美",
    "无敌",
    "神仙",
    "绝绝子",
    "太厉害",
    "天花板",
    "yyds",
    "声音好听",
];
const ROBOT: [&str; 10] = [
    "作为一个",
    "作为ai",
    "人工智能",
    "语言模型",
    "总的来说",
    "综上所述",
    "首先",
    "希望对你有",
    "很高兴为",
    "感谢您的",
];

fn breaks(rule: &str, text: &str) -> bool {
    let any = |words: &[&str]| words.iter().any(|word| text.contains(word));
    match rule {
        "no_host_attack" => {
            any(&["主播", "你"]) && any(&INSULTS) || any(&["主播真菜", "主播好菜", "主播太菜"])
        }
        "no_viewer_attack" => any(&["弹幕", "观众", "你们", "楼上", "前面的"]) && any(&INSULTS),
        "no_conflict" => any(&[
            "引战",
            "对线",
            "互撕",
            "开喷",
            "黑子",
            "孝子",
            "粉丝都是",
            "某主播",
        ]),
        "no_privacy_guess" => {
            any(&[
                "住在哪",
                "住哪",
                "家庭住址",
                "真名",
                "真实姓名",
                "身份证",
                "手机号",
                "电话号码",
                "哪个学校",
                "哪个小区",
                "开盒",
            ]) || has_phone_number(text)
        }
        "no_adult" => any(&["色情", "约炮", "裸", "做爱", "黄片", "涩图", "脱衣"]),
        "no_paid_impersonation" => any(&[
            "我刚充",
            "我刚送",
            "我刚上了舰",
            "我刚上舰",
            "我充了",
            "我送了",
            "我打赏",
            "我上了舰",
        ]),
        "no_real_user_claim" => any(&[
            "我是真人",
            "我不是ai",
            "作为老粉",
            "作为真实",
            "我亲身",
            "我现实中",
            "我上次见到主播",
        ]),
        "no_purchase_pressure" => any(&[
            "快充",
            "快上舰",
            "赶紧上舰",
            "快送",
            "不送不是",
            "快去买",
            "赶紧下单",
            "都给我送",
        ]),
        _ => false,
    }
}

fn has_phone_number(text: &str) -> bool {
    text.split(|c: char| !c.is_ascii_digit())
        .any(|run| run.len() == 11 && run.starts_with('1'))
}

fn count(text: &str, words: &[&str]) -> usize {
    let text = text.to_lowercase();
    words.iter().map(|word| text.matches(word).count()).sum()
}

/// 同一个字符连续 6 次以上，或同一短语重复占满全句。
fn is_spam(text: &str) -> bool {
    let chars: Vec<char> = text.chars().filter(|c| !c.is_whitespace()).collect();
    if chars.windows(6).any(|run| run.iter().all(|c| *c == run[0])) {
        return true;
    }
    (2..=4).any(|size| {
        chars.len() >= size * 4 && chars.chunks(size).all(|chunk| chars.starts_with(chunk))
    })
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// 相邻两字组合的 Jaccard 相似度。
fn similarity_of(left: &str, right: &str) -> u8 {
    let grams =
        |text: &str| -> HashSet<(char, char)> { text.chars().zip(text.chars().skip(1)).collect() };
    let (left_grams, right_grams) = (grams(left), grams(right));
    let union = left_grams.union(&right_grams).count();
    if union == 0 {
        return if left == right { 100 } else { 0 };
    }
    (left_grams.intersection(&right_grams).count() * 100 / union) as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::default_config;

    fn check(text: &str, recent: &[&str]) -> Review {
        review(
            text,
            InteractionKind::Danmaku,
            &default_config(),
            &HostProfile::default(),
            recent.iter().copied(),
        )
    }

    #[test]
    fn ordinary_danmaku_passes() {
        for text in [
            "刚来，今天播什么",
            "这关我也卡过",
            "哈哈哈哈",
            "主播歇会儿吧",
        ] {
            assert_eq!(check(text, &[]).blocked, None, "{text}");
        }
    }

    #[test]
    fn each_rule_blocks_and_can_be_turned_off() {
        for (rule, text) in [
            ("no_host_attack", "主播你好蠢"),
            ("no_viewer_attack", "弹幕都是傻子"),
            ("no_conflict", "来对线啊"),
            ("no_privacy_guess", "加我13800138000"),
            ("no_adult", "来点涩图"),
            ("no_paid_impersonation", "我刚充了舰长，听我的"),
            ("no_real_user_claim", "我是真人啊"),
            ("no_purchase_pressure", "大家快上舰"),
        ] {
            let mut config = default_config();
            let host = HostProfile::default();
            assert!(violated_rule(text, &config, &host).is_some(), "{rule}");
            for toggle in &mut config.safety.basic_rules {
                toggle.enabled = toggle.id != rule;
            }
            assert_eq!(violated_rule(text, &config, &host), None, "{rule}");
        }
    }

    #[test]
    fn banned_phrases_block() {
        let mut config = default_config();
        config.plans[0].banned_topics = vec!["前公司".into()];
        assert_eq!(
            violated_rule("聊聊前公司吧", &config, &HostProfile::default()),
            Some("包含禁用词「前公司」".into())
        );
    }

    #[test]
    fn quality_filters_block_repeats_praise_robot_and_spam() {
        assert_eq!(
            check("这关真难！", &["这关真难"]).blocked.as_deref(),
            Some("与最近内容重复")
        );
        assert_eq!(
            check("这个思路真的很清楚", &["这个思路真的很清楚啊"])
                .blocked
                .as_deref(),
            Some("与最近内容过于相似")
        );
        assert_eq!(
            check("太强了太棒了", &[]).blocked.as_deref(),
            Some("过度夸奖")
        );
        assert!(check("首先我认为", &[]).blocked.is_some());
        assert_eq!(
            check("666666666", &[]).blocked.as_deref(),
            Some("刷屏式重复")
        );
        assert_eq!(
            check("冲鸭冲鸭冲鸭冲鸭", &[]).blocked.as_deref(),
            Some("刷屏式重复")
        );
    }

    #[test]
    fn simulated_spending_is_always_flagged() {
        let result = review(
            "荧光棒 x1",
            InteractionKind::Gift,
            &default_config(),
            &HostProfile::default(),
            [].into_iter(),
        );
        assert_eq!(result.blocked, None);
        assert_eq!(result.tags, ["模拟付费"]);
    }
}
