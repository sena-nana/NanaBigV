//! 本地兜底文案：没有配置模型或请求失败时使用。只求像弹幕、不出错。

use crate::config::TopicCard;
use crate::planner::{Intent, InteractionKind, Reaction};
use crate::rng::Rng;

pub(crate) fn content(intent: &Intent, topic: Option<&TopicCard>, rng: &mut Rng) -> String {
    match intent.kind {
        InteractionKind::Gift => return pick(rng, &["荧光棒 x1", "小花花 x3", "应援灯牌 x1"]),
        InteractionKind::Membership => return "开通了舰长".into(),
        InteractionKind::SuperChat => {
            return pick(
                rng,
                &["这段可以展开讲讲吗，想听思路", "支持一下，慢慢来不着急"],
            );
        }
        InteractionKind::Danmaku => {}
    }
    let recommended = topic
        .filter(|_| intent.on_topic)
        .map(|topic| topic.recommended_danmaku.as_slice())
        .unwrap_or_default();
    if !recommended.is_empty() {
        return recommended[rng.index(recommended.len())].clone();
    }
    match intent.reaction {
        Reaction::Question => pick(
            rng,
            &[
                "这是为什么呀",
                "刚来，前面讲了啥",
                "这个难不难",
                "然后呢然后呢",
                "主播平时也这样吗",
                "有没有新手能看懂的版本",
                "这里没听清，能再说一遍吗",
                "接下来打算干嘛",
            ],
        ),
        Reaction::Support => pick(
            rng,
            &[
                "稳住，能行",
                "慢慢来不着急",
                "听着很舒服",
                "这段讲得清楚",
                "陪你播到下播",
                "来了来了",
            ],
        ),
        Reaction::Joke => pick(
            rng,
            &[
                "哈哈哈哈",
                "节目效果拉满",
                "已截图",
                "这句我记下来了",
                "笑出声了",
                "梅开二度",
            ],
        ),
        Reaction::Roast => pick(
            rng,
            &[
                "嘴上说着不急",
                "这操作我熟，我也这么翻过",
                "说好的五分钟呢",
                "懂了，下次还敢",
            ],
        ),
        Reaction::Advice => pick(
            rng,
            &[
                "要不换个思路试试",
                "先喝口水再说",
                "可以问问弹幕的意见",
                "先存个档吧",
            ],
        ),
        _ => pick(
            rng,
            &[
                "确实",
                "有道理",
                "我也是这么想的",
                "跟上了",
                "懂了懂了",
                "+1",
            ],
        ),
    }
}

pub(crate) fn amount(intent: &Intent) -> Option<String> {
    match intent.kind {
        InteractionKind::Gift => Some("¥10".into()),
        InteractionKind::SuperChat if intent.intensity >= 5 => Some("¥50".into()),
        InteractionKind::SuperChat => Some("¥30".into()),
        _ => None,
    }
}

fn pick(rng: &mut Rng, options: &[&str]) -> String {
    options[rng.index(options.len())].to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{MemoryScope, default_config};
    use crate::safety::review;

    #[test]
    fn local_lines_always_pass_the_default_gate() {
        let config = default_config();
        for reaction in [
            Reaction::Question,
            Reaction::Support,
            Reaction::Joke,
            Reaction::Roast,
            Reaction::Advice,
            Reaction::Agreement,
        ] {
            for seed in 0..60 {
                let intent = Intent {
                    audience_id: "a".into(),
                    audience_name: "a".into(),
                    group_name: "a".into(),
                    style: vec![],
                    background: String::new(),
                    instructions: None,
                    memory_scope: MemoryScope::CurrentSessionOnly,
                    remembered: false,
                    kind: InteractionKind::Danmaku,
                    reaction,
                    intensity: 2,
                    on_topic: false,
                };
                let line = content(&intent, None, &mut Rng::new(&seed.to_string()));
                let result = review(
                    &line,
                    intent.kind,
                    &config,
                    &Default::default(),
                    [].into_iter(),
                );
                assert_eq!(result.blocked, None, "{line}");
            }
        }
    }
}
