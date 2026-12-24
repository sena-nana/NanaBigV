//! 练后分析：对照整场文字稿和观众反应，指出讲法上哪里可以更好。
//!
//! 引用在本地核对，文字稿里找不到的建议不保留。

use crate::audience::{number, parse_object};
use crate::clock::duration_label;
use crate::transcript::{Line, Source, long_pauses};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const MAX_PRACTICES: usize = 30;
/// 主播说的话太少就没有什么可分析。
const MIN_HOST_CHARS: usize = 60;
/// 文字稿过长时保留开头和结尾。
const HEAD_CHARS: usize = 12_000;
const TAIL_CHARS: usize = 36_000;
const MAX_POINTS: usize = 12;
const MAX_GOALS: usize = 3;

pub const SYSTEM: &str = "你是直播教练，帮助主播改进讲故事和引导话题的方法。对照文字稿和观众反应，\
只说有依据的具体建议，不打分，不评价主播本人。文字稿来自语音识别，可能有错字，不要挑错字。只返回一个 JSON 对象，顶层直接是 output 里的各个字段，一个都不能少；output 里写的是各字段的说明，换成实际内容，不要照抄。不要输出解释。";

/// 一次练习：文字稿、观众投入程度的变化，以及分析。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Practice {
    /// 开始时间，毫秒。
    pub id: u64,
    pub title: String,
    pub duration_ms: u64,
    pub lines: Vec<Line>,
    /// (距开场多少毫秒, 全场平均投入程度)
    #[serde(default)]
    pub interest: Vec<(u64, u8)>,
    #[serde(default)]
    pub analysis: Option<Analysis>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Analysis {
    pub points: Vec<Point>,
    /// 下次最值得改的 1 到 3 件事。
    pub goals: Vec<String>,
    pub progress: Vec<Progress>,
    /// 因为引用核对不上而去掉的条数。
    pub dropped: usize,
    /// 文字稿太长，中间一段没有交给模型。
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Area {
    Opening,
    Story,
    Topic,
    Audience,
}

impl Area {
    pub const ALL: [Self; 4] = [Self::Opening, Self::Story, Self::Topic, Self::Audience];

    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "开头",
            Self::Story => "讲故事",
            Self::Topic => "引导话题",
            Self::Audience => "观众互动",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Point {
    pub area: Area,
    /// 值得保留的做法，而不是要改的地方。
    pub good: bool,
    /// 引用的主播原话所在的行。
    pub line: u64,
    pub quote: String,
    /// 当时的观众反应所在的行。
    pub reaction: Option<u64>,
    pub comment: String,
    /// 换个讲法的示例。
    pub rewrite: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    Better,
    Same,
    Unclear,
}

impl Change {
    pub fn label(self) -> &'static str {
        match self {
            Self::Better => "有改善",
            Self::Same => "还可以改",
            Self::Unclear => "这次没用上",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub goal: String,
    pub change: Change,
    pub note: String,
}

impl Practice {
    pub fn worth_analysing(&self) -> bool {
        let host = self.lines.iter().filter(|line| line.source.is_host());
        host.map(|line| line.text.chars().count()).sum::<usize>() >= MIN_HOST_CHARS
    }

    pub fn line(&self, id: u64) -> Option<&Line> {
        self.lines.iter().find(|line| line.id == id)
    }
}

/// 字段说明。小模型会把它们原样抄回来，解析时据此丢弃。
const COMMENT: &str = "哪里好或哪里可以更好，以及观众当时的反应说明了什么";
const GOAL: &str = "下次最值得改的 1 到 3 件事，每条一句话，具体可做";

/// 返回提示词，以及文字稿是否因为太长而省略了中间一段。
pub fn prompt(practice: &Practice, previous_goals: &[String]) -> (String, bool) {
    let (transcript, truncated) = shorten(&practice.lines);
    let pauses: Vec<_> = long_pauses(&practice.lines)
        .into_iter()
        .map(|(line, ms)| format!("#{line} 之后停了 {} 秒", ms / 1_000))
        .collect();
    let interest: Vec<_> = practice
        .interest
        .iter()
        .map(|(at, value)| format!("{} {value}", duration_label(*at)))
        .collect();
    let prompt = json!({
        "task": "分析主播这次练习里怎么讲故事、怎么引导话题。",
        "look_at": {
            "opening": "多久进入正题，有没有让人想听下去",
            "story": "铺垫、转折和结尾是否清楚，哪一段拖沓",
            "topic": "话题转换是否自然，有没有给观众留下能接的话",
            "audience": "哪些观众反应本可以展开，却错过了",
        },
        "output": {
            "points": [{
                "area": "opening | story | topic | audience",
                "good": "true 表示值得保留的做法",
                "line": "主播原话的行号，数字",
                "quote": "从这一行里逐字摘出的一段，不超过 40 字",
                "reaction": "当时观众反应的行号，没有则为 null",
                "comment": COMMENT,
                "rewrite": "换个讲法的示例，用主播的口吻直接写出来；good 为 true 时留空",
            }],
            "goals": [GOAL],
            "progress": [{"goal": "照抄 previousGoals 里的一条", "change": "better | same | unclear", "note": "依据"}],
        },
        "constraints": [
            "points 按重要程度排列，不超过 10 条",
            "有悬念、有画面、引出反应或让投入程度上升的地方是做得好的，good 写 true，不硬挑毛病；没有就不写",
            "每条 comment 只谈那一句的具体内容，不同的条目不说同样的话",
            "rewrite 要比原话更抓人，不加“我感到很惊讶”这类直接说出感受的话",
            "quote 必须逐字出现在文字稿里，编造的引用会被丢弃",
            "观众沉默也是反应：对照沉默和投入程度下降的位置找原因",
            "不评价语气、音量和表情，文字稿里看不出来",
            "previousGoals 为空时 progress 为空数组",
        ],
        "title": practice.title,
        "duration": duration_label(practice.duration_ms),
        "previousGoals": previous_goals,
        "transcript": transcript,
        "longPauses": pauses,
        "averageInterest": interest,
    })
    .to_string();
    (prompt, truncated)
}

fn shorten(lines: &[Line]) -> (Vec<String>, bool) {
    let all: Vec<String> = lines.iter().map(Line::for_model).collect();
    let size = |line: &String| line.chars().count();
    if all.iter().map(size).sum::<usize>() <= HEAD_CHARS + TAIL_CHARS {
        return (all, false);
    }
    let fitting = |lines: &mut dyn Iterator<Item = &String>, budget: usize| {
        let mut used = 0;
        lines
            .take_while(|line| {
                used += size(line);
                used <= budget
            })
            .count()
    };
    let head = fitting(&mut all.iter(), HEAD_CHARS);
    let tail = fitting(&mut all.iter().rev(), TAIL_CHARS);
    let mut kept = all[..head].to_vec();
    kept.push("（中间一段太长，已省略）".into());
    kept.extend_from_slice(&all[all.len() - tail..]);
    (kept, true)
}

pub fn parse(
    raw: &str,
    lines: &[Line],
    previous_goals: &[String],
    truncated: bool,
) -> Result<Analysis, String> {
    let value = parse_object(raw)?;
    let points = value["points"]
        .as_array()
        .ok_or("模型返回缺少 points 数组")?;
    let mut analysis = Analysis {
        truncated,
        ..Analysis::default()
    };
    for point in points.iter().take(MAX_POINTS) {
        match check(point, lines) {
            // 换汤不换药的评语只留第一条。
            Some(point) if analysis.points.iter().any(|it| it.comment == point.comment) => {}
            Some(point) => analysis.points.push(point),
            None => analysis.dropped += 1,
        }
    }
    analysis.goals = value["goals"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|goal| goal.as_str().map(str::trim))
        .filter(|goal| !goal.is_empty() && *goal != GOAL)
        .take(MAX_GOALS)
        .map(String::from)
        .collect();
    analysis.progress = value["progress"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let named = normalize(item["goal"].as_str()?);
            let goal = previous_goals
                .iter()
                .find(|goal| normalize(goal) == named)?;
            Some(Progress {
                goal: goal.clone(),
                change: serde_json::from_value(item["change"].clone()).ok()?,
                note: text(&item["note"]),
            })
        })
        .collect();
    if analysis.points.is_empty() && analysis.goals.is_empty() {
        return Err("模型没有给出能在文字稿里核对的建议".into());
    }
    Ok(analysis)
}

/// 引用必须真的出现在主播的话里；行号写错但原话存在时，改成正确的行。
fn check(point: &Value, lines: &[Line]) -> Option<Point> {
    let quote = text(&point["quote"]);
    let needle = normalize(&quote);
    let comment = text(&point["comment"]);
    if needle.is_empty() || comment.is_empty() || comment == COMMENT {
        return None;
    }
    let said = |line: &&Line| line.source.is_host() && normalize(&line.text).contains(&needle);
    let claimed = number(&point["line"]).map(|line| line as u64);
    let line = lines
        .iter()
        .filter(|line| Some(line.id) == claimed)
        .find(said)
        .or_else(|| lines.iter().find(said))?;
    let reaction = number(&point["reaction"]).map(|id| id as u64).filter(|id| {
        lines
            .iter()
            .any(|line| line.id == *id && line.source == Source::Audience)
    });
    let good = point["good"].as_bool().unwrap_or(false);
    Some(Point {
        area: serde_json::from_value(point["area"].clone()).ok()?,
        good,
        line: line.id,
        quote,
        reaction,
        comment,
        rewrite: if good {
            String::new()
        } else {
            text(&point["rewrite"])
        },
    })
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_string()
}

/// 只比较文字，标点和空格常被模型改动。
fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{Reaction, Transcript};

    fn practice() -> Practice {
        let mut transcript = Transcript::default();
        transcript.host(Source::Voice, "先说一下，我昨天出门忘带钥匙。", 0, 4_000);
        transcript.audience(
            Reaction {
                name: "白塔".into(),
                text: "后来怎么进去的".into(),
                ..Reaction::default()
            },
            6_000,
        );
        transcript.host(
            Source::Voice,
            "这个等会再说，我们先看看天气。",
            20_000,
            24_000,
        );
        Practice {
            id: 1,
            title: "日常杂谈".into(),
            duration_ms: 30_000,
            lines: transcript.into_lines(),
            interest: vec![(5_000, 60), (25_000, 35)],
            analysis: None,
        }
    }

    #[test]
    fn the_prompt_carries_pauses_interest_and_old_goals() {
        let (prompt, truncated) = prompt(&practice(), &["早点进正题".into()]);
        assert!(!truncated);
        for expected in [
            "#1 之后停了 16 秒",
            "00:25 35",
            "早点进正题",
            "后来怎么进去的",
        ] {
            assert!(prompt.contains(expected), "{expected}");
        }
        assert!(!prompt.contains("白塔"));
    }

    #[test]
    fn quotes_are_checked_against_the_transcript() {
        let raw = r#"{"points":[
            {"area":"audience","good":false,"line":1,"quote":"这个等会再说,我们先看看天气","reaction":2,"comment":"观众在追问","rewrite":"后来啊，我爬窗了"},
            {"area":"story","line":1,"quote":"我爬了三层楼","comment":"编造的"},
            {"area":"story","line":2,"quote":"后来怎么进去的","comment":"这是观众说的"},
            {"area":"opening","good":true,"line":"1","quote":"我昨天出门忘带钥匙","reaction":3,"comment":"有悬念","rewrite":"不该保留"},
            {"area":"story","line":1,"quote":"忘带钥匙","comment":"有悬念"}
        ],"goals":["接住追问","","二","三","四"],"progress":[{"goal":"早点进正题","change":"better","note":"直接开讲"},{"goal":"没有这条","change":"same"}]}"#;
        let practice = practice();
        let analysis = parse(raw, &practice.lines, &["早点进正题".into()], false).unwrap();
        assert_eq!((analysis.points.len(), analysis.dropped), (2, 2));
        assert_eq!(analysis.points[0].line, 3, "行号按原话纠正");
        assert_eq!(analysis.points[0].reaction, Some(2));
        assert_eq!(
            analysis.points[1].reaction, None,
            "主播的话不能当成观众反应"
        );
        assert!(analysis.points[1].rewrite.is_empty());
        assert_eq!(analysis.goals, ["接住追问", "二", "三"]);
        assert_eq!(analysis.progress.len(), 1);
        assert_eq!(analysis.progress[0].change, Change::Better);
    }

    #[test]
    fn nothing_verifiable_is_a_failure() {
        let practice = practice();
        let raw = r#"{"points":[{"area":"story","quote":"没说过的话","comment":"x"}]}"#;
        assert!(parse(raw, &practice.lines, &[], false).is_err());
        assert!(parse("{}", &practice.lines, &[], false).is_err());
        let quote = &practice.lines[0].text;
        let copied = json!({
            "points": [{"area": "story", "quote": quote, "comment": COMMENT}],
            "goals": [GOAL],
        });
        assert!(
            parse(&copied.to_string(), &practice.lines, &[], false).is_err(),
            "照抄说明不算分析"
        );
    }

    #[test]
    fn very_long_transcripts_keep_both_ends() {
        let mut transcript = Transcript::default();
        for index in 0..2_000 {
            transcript.host(
                Source::Voice,
                &format!("第{index}句，{}", "说".repeat(30)),
                index,
                index,
            );
        }
        let (kept, truncated) = shorten(transcript.lines());
        assert!(truncated);
        assert!(kept[0].contains("第0句") && kept.last().unwrap().contains("第1999句"));
        let total: usize = kept.iter().map(|line| line.chars().count()).sum();
        assert!(total <= HEAD_CHARS + TAIL_CHARS + 20);
    }

    #[test]
    fn a_few_words_are_not_worth_analysing() {
        let mut practice = practice();
        assert!(!practice.worth_analysing());
        practice.lines[0].text = "说".repeat(60);
        assert!(practice.worth_analysing());
    }
}
