//! 本场时间线：主播说的每句话，以及没有新输入时的救场，各算一个话轮。
//! 候选和上屏内容记下自己属于哪个话轮，因此能看出它在回应什么。

/// 上下文窗口只保留几分钟，时间线要能往回翻，单独设上限。
const MAX_TURNS: usize = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnKind {
    Voice,
    EchoLive,
    /// 冷场或手动救场，没有对应的输入。
    Rescue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    /// 本场内的序号，从 1 开始。
    pub id: u64,
    pub kind: TurnKind,
    pub text: String,
    pub at: u64,
}

#[derive(Debug, Default)]
pub struct Timeline {
    /// 新的在后。
    turns: Vec<Turn>,
    last_id: u64,
}

impl Timeline {
    pub fn open(&mut self, kind: TurnKind, text: String, at: u64) -> u64 {
        self.last_id += 1;
        self.turns.push(Turn {
            id: self.last_id,
            kind,
            text,
            at,
        });
        if self.turns.len() > MAX_TURNS {
            self.turns.remove(0);
        }
        self.last_id
    }

    pub fn turns(&self) -> &[Turn] {
        &self.turns
    }

    /// 最近一次输入所在的话轮。
    pub fn last_input(&self) -> Option<u64> {
        self.turns
            .iter()
            .rev()
            .find(|turn| turn.kind != TurnKind::Rescue)
            .map(|turn| turn.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_turns_are_dropped_but_ids_keep_growing() {
        let mut timeline = Timeline::default();
        for index in 0..MAX_TURNS as u64 + 5 {
            timeline.open(TurnKind::Voice, index.to_string(), index);
        }
        assert_eq!(timeline.turns().len(), MAX_TURNS);
        assert_eq!(timeline.turns()[0].id, 6);
    }

    #[test]
    fn rescues_do_not_count_as_input() {
        let mut timeline = Timeline::default();
        assert_eq!(timeline.last_input(), None);
        let voice = timeline.open(TurnKind::Voice, "你好".into(), 0);
        timeline.open(TurnKind::Rescue, "手动救场".into(), 1);
        assert_eq!(timeline.last_input(), Some(voice));
    }
}
