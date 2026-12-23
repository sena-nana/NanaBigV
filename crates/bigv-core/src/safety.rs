//! 观众反应和提词的闸门：硬规则、禁用词和质量过滤。
//!
//! 这是本地词表判定，只拦得住明说出来的内容；同样的规则也写进提示词，
//! 由模型先行规避。内容只给主播自己看，不再逐条人工审核。

use crate::config::LiveAssistConfig;
use crate::memory::HostProfile;
use std::collections::HashSet;

/// 与最近某条相似到这个程度就算重复。
const SIMILAR: u8 = 70;

/// Agent 观众的一条反应为什么不能出现；`None` 表示可以。
pub fn blocked_reason<'a>(
    text: &str,
    config: &LiveAssistConfig,
    host: &HostProfile,
    recent: impl Iterator<Item = &'a str>,
) -> Option<String> {
    if let Some(rule) = violated_rule(text, config, host) {
        return Some(rule);
    }
    let normalized = normalize(text);
    let (mut duplicate, mut similar) = (false, false);
    for other in recent {
        let other = normalize(other);
        duplicate |= other == normalized;
        similar |= similarity_of(&normalized, &other) >= SIMILAR;
    }
    [
        ("duplicate", duplicate, "与最近内容重复"),
        ("similar_sentence", similar, "与最近内容过于相似"),
        ("over_praise", count(text, &PRAISE) >= 2, "过度夸奖"),
        (
            "robot_tone",
            count(text, &ROBOT) > 0 || text.chars().count() > 60,
            "机器人腔或过长",
        ),
        ("spam_limit", is_spam(text), "刷屏式重复"),
    ]
    .into_iter()
    .find(|(id, hit, _)| *hit && config.safety.filter_enabled(id))
    .map(|(.., reason)| reason.to_string())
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

/// 只检查安全规则和禁用词；提词用它，不管质量。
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

    fn check(text: &str, recent: &[&str]) -> Option<String> {
        blocked_reason(
            text,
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
            assert_eq!(check(text, &[]), None, "{text}");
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
            check("这关真难！", &["这关真难"]).as_deref(),
            Some("与最近内容重复")
        );
        assert_eq!(
            check("这个思路真的很清楚", &["这个思路真的很清楚啊"]).as_deref(),
            Some("与最近内容过于相似")
        );
        assert_eq!(check("太强了太棒了", &[]).as_deref(), Some("过度夸奖"));
        assert!(check("首先我认为", &[]).is_some());
        assert_eq!(check("666666666", &[]).as_deref(), Some("刷屏式重复"));
        assert_eq!(
            check("冲鸭冲鸭冲鸭冲鸭", &[]).as_deref(),
            Some("刷屏式重复")
        );
    }
}
