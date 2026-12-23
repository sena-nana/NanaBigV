//! 一场的文字稿：主播说的每句话和观众的每条反应，按时间排开。

use crate::clock::duration_label;
use serde::{Deserialize, Serialize};

/// 主播停顿多久算明显的沉默，写进分析。
const LONG_PAUSE_MS: u64 = 8_000;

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

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// 主播说的话，包括手动输入。
    Voice,
    /// 主播在 Echo-Live 里打的字。
    EchoLive,
    Audience,
}

impl Source {
    pub fn is_host(self) -> bool {
        self != Self::Audience
    }
}

/// 观众的一条反应，来自 Agent 或真实直播间。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reaction {
    pub name: String,
    pub kind: InteractionKind,
    pub text: String,
    pub amount: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    /// 本场内的序号，从 1 开始。
    pub id: u64,
    /// 距开场多少毫秒；主播的话取开口时间。
    pub at: u64,
    /// 说完的时间。
    pub until: u64,
    pub source: Source,
    /// 观众昵称；主播为空。
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub kind: InteractionKind,
    pub text: String,
    #[serde(default)]
    pub amount: Option<String>,
}

impl Line {
    /// 给模型看的一行。不带昵称：真实观众的名字不外发。
    pub fn for_model(&self) -> String {
        let who = match (self.source, self.kind) {
            (Source::Voice | Source::EchoLive, _) => "主播",
            (Source::Audience, InteractionKind::Danmaku) => "观众弹幕",
            (Source::Audience, kind) => kind.label(),
        };
        format!(
            "#{} [{}] {who}：{}",
            self.id,
            duration_label(self.at),
            self.text
        )
    }
}

#[derive(Debug, Default)]
pub struct Transcript {
    lines: Vec<Line>,
    last_id: u64,
    /// 最多保留多少行，0 表示不限。
    limit: usize,
}

impl Transcript {
    pub fn with_limit(limit: usize) -> Self {
        Self {
            limit,
            ..Self::default()
        }
    }

    pub fn host(&mut self, source: Source, text: &str, at: u64, until: u64) -> u64 {
        self.push(Line {
            id: 0,
            at,
            until: until.max(at),
            source,
            name: String::new(),
            kind: InteractionKind::Danmaku,
            text: text.trim().to_string(),
            amount: None,
        })
    }

    pub fn audience(&mut self, reaction: Reaction, at: u64) -> u64 {
        self.push(Line {
            id: 0,
            at,
            until: at,
            source: Source::Audience,
            name: reaction.name,
            kind: reaction.kind,
            text: reaction.text,
            amount: reaction.amount,
        })
    }

    fn push(&mut self, mut line: Line) -> u64 {
        self.last_id += 1;
        line.id = self.last_id;
        self.lines.push(line);
        if self.limit > 0 && self.lines.len() > self.limit {
            self.lines.remove(0);
        }
        self.last_id
    }

    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    pub fn last_id(&self) -> u64 {
        self.last_id
    }

    pub fn after(&self, id: u64) -> impl Iterator<Item = &Line> {
        self.lines.iter().filter(move |line| line.id > id)
    }

    pub fn into_lines(self) -> Vec<Line> {
        self.lines
    }

    /// 从最后往前取，总字数不超过 `chars`，按时间顺序返回。
    pub fn tail(&self, chars: usize) -> Vec<String> {
        let mut left = chars;
        let mut tail: Vec<String> = self
            .lines
            .iter()
            .rev()
            .map(Line::for_model)
            .take_while(|line| {
                let size = line.chars().count();
                let fits = size <= left;
                left = left.saturating_sub(size);
                fits
            })
            .collect();
        tail.reverse();
        tail
    }
}

/// 主播说的两句话之间的长停顿：(从哪一行之后, 停了多少毫秒)。
pub fn long_pauses(lines: &[Line]) -> Vec<(u64, u64)> {
    let host: Vec<&Line> = lines.iter().filter(|line| line.source.is_host()).collect();
    host.windows(2)
        .map(|pair| (pair[0].id, pair[1].at.saturating_sub(pair[0].until)))
        .filter(|(_, pause)| *pause >= LONG_PAUSE_MS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reaction(text: &str) -> Reaction {
        Reaction {
            name: "青柚加冰".into(),
            text: text.into(),
            ..Reaction::default()
        }
    }

    #[test]
    fn names_never_reach_the_model() {
        let mut transcript = Transcript::default();
        transcript.host(Source::Voice, " 开播了 ", 61_000, 62_000);
        transcript.audience(reaction("来了"), 63_000);
        assert_eq!(
            transcript.tail(1_000),
            ["#1 [01:01] 主播：开播了", "#2 [01:03] 观众弹幕：来了"]
        );
    }

    #[test]
    fn tail_keeps_the_latest_lines_within_the_budget() {
        let mut transcript = Transcript::default();
        for index in 0..50 {
            transcript.host(Source::Voice, &format!("第{index}句"), index, index);
        }
        let tail = transcript.tail(60);
        assert!(!tail.is_empty() && tail.len() < 50);
        assert!(tail.last().unwrap().contains("第49句"));
    }

    #[test]
    fn a_limited_transcript_drops_the_oldest_but_ids_keep_growing() {
        let mut transcript = Transcript::with_limit(2);
        for text in ["一", "二", "三"] {
            transcript.host(Source::Voice, text, 0, 0);
        }
        assert_eq!(transcript.lines().len(), 2);
        assert_eq!(transcript.lines()[0].id, 2);
        assert_eq!(transcript.after(2).count(), 1);
    }

    #[test]
    fn pauses_are_measured_between_the_end_and_the_next_start() {
        let mut transcript = Transcript::default();
        transcript.host(Source::Voice, "先说到这", 0, 5_000);
        transcript.audience(reaction("然后呢"), 9_000);
        transcript.host(Source::Voice, "接着说", 15_000, 16_000);
        transcript.host(Source::Voice, "再说", 18_000, 19_000);
        assert_eq!(long_pauses(transcript.lines()), [(1, 10_000)]);
    }
}
