//! 近期输入的滑动窗口。

use serde::Serialize;

const WINDOW_MS: u64 = 300_000;
const MAX_EVENTS: usize = 80;
const MAX_CONTENT_CHARS: usize = 2_000;
const SUMMARY_CHARS: usize = 120;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ContextSourceKind {
    Voice,
    EchoLive,
    /// 契约预留：V1 不处理视觉输入。
    Vision,
}

pub struct ContextEventInput {
    pub source: ContextSourceKind,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextEvent {
    pub id: u64,
    pub source: ContextSourceKind,
    pub content: String,
    pub summary: String,
    pub received_at: u64,
}

#[derive(Debug, Default)]
pub struct ContextWindowState {
    /// 新的在前。
    events: Vec<ContextEvent>,
    next_id: u64,
}

impl ContextWindowState {
    pub fn submit(&mut self, input: ContextEventInput, now: u64) {
        let content = limit_chars(input.content.trim(), MAX_CONTENT_CHARS);
        if content.is_empty() || input.source == ContextSourceKind::Vision {
            return;
        }
        self.next_id += 1;
        self.events.insert(
            0,
            ContextEvent {
                id: self.next_id,
                source: input.source,
                summary: limit_chars(&content, SUMMARY_CHARS),
                content,
                received_at: now,
            },
        );
        self.prune(now);
    }

    /// 窗口内的输入，新的在前。
    pub fn snapshot(&mut self, now: u64) -> Vec<ContextEvent> {
        self.prune(now);
        self.events.clone()
    }

    pub fn clear(&mut self) {
        self.events.clear();
    }

    fn prune(&mut self, now: u64) {
        self.events
            .retain(|event| now.saturating_sub(event.received_at) <= WINDOW_MS);
        self.events.truncate(MAX_EVENTS);
    }
}

fn limit_chars(value: &str, limit: usize) -> String {
    match value.char_indices().nth(limit) {
        Some((end, _)) => format!("{}…", &value[..end]),
        None => value.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn submit(state: &mut ContextWindowState, source: ContextSourceKind, text: &str, now: u64) {
        state.submit(
            ContextEventInput {
                source,
                content: text.into(),
            },
            now,
        );
    }

    #[test]
    fn newest_first_and_blank_or_vision_ignored() {
        let mut state = ContextWindowState::default();
        submit(&mut state, ContextSourceKind::Voice, " 第一句 ", 1_000);
        submit(&mut state, ContextSourceKind::Voice, "   ", 1_500);
        submit(&mut state, ContextSourceKind::Vision, "画面", 1_600);
        submit(&mut state, ContextSourceKind::EchoLive, "字幕", 2_000);
        let events = state.snapshot(2_000);
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].content, "字幕");
        assert_eq!(events[1].content, "第一句");
    }

    #[test]
    fn old_and_excess_events_are_pruned() {
        let mut state = ContextWindowState::default();
        submit(&mut state, ContextSourceKind::Voice, "过期输入", 1_000);
        for index in 0..90 {
            submit(
                &mut state,
                ContextSourceKind::Voice,
                &format!("输入 {index}"),
                302_000 + index,
            );
        }
        let events = state.snapshot(302_100);
        assert_eq!(events.len(), MAX_EVENTS);
        assert!(events.iter().all(|event| event.content != "过期输入"));
    }

    #[test]
    fn long_input_is_cut_on_character_boundaries() {
        let mut state = ContextWindowState::default();
        submit(
            &mut state,
            ContextSourceKind::Voice,
            &"长".repeat(130),
            1_000,
        );
        let event = &state.snapshot(1_000)[0];
        assert_eq!(event.summary.chars().count(), SUMMARY_CHARS + 1);
        assert_eq!(event.content.chars().count(), 130);
    }
}
