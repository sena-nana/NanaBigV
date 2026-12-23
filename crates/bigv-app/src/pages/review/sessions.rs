//! 一场直播的互动记录，按话轮排开。

use crate::model::{Msg, Removal};
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::widgets::{
    action, avatar, body, choices, col, grow_col, note, page, plate, press, row_of, styled,
};
use bigv_core::clock::session_label;
use bigv_core::config::{GenerationRecord, RecordStatus};
use bigv_core::planner::InteractionKind;
use nana_ui::runtime::view::{
    AnyView, EachExt, IntoView, WhenExt, computed, empty_state, select, signal, status_badge,
    widget,
};
use nana_ui::runtime::{
    AlignSpec, LengthSpec, SelectChanged, SelectOption, SemanticColorRole, Stack, StatusTone,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq)]
struct SessionSummary {
    /// 开播时间；旧记录没有场次，都归在 0。
    id: u64,
    name: String,
    total: usize,
    shown: usize,
    rewritten: usize,
    ignored: usize,
    blocked: usize,
}

/// 最近的场次在前。
fn summarize(records: &[GenerationRecord]) -> Vec<SessionSummary> {
    let mut sessions: Vec<SessionSummary> = Vec::new();
    for record in records {
        let index = sessions
            .iter()
            .position(|session| session.id == record.session)
            .unwrap_or_else(|| {
                let name = match record.session {
                    0 => "更早的记录".to_string(),
                    at if record.demo => format!("{} 演练", session_label(at)),
                    at => session_label(at),
                };
                sessions.push(SessionSummary {
                    id: record.session,
                    name,
                    total: 0,
                    shown: 0,
                    rewritten: 0,
                    ignored: 0,
                    blocked: 0,
                });
                sessions.len() - 1
            });
        let session = &mut sessions[index];
        session.total += 1;
        match record.status {
            RecordStatus::Adopted => session.shown += 1,
            RecordStatus::Rewritten => {
                session.shown += 1;
                session.rewritten += 1;
            }
            RecordStatus::Ignored => session.ignored += 1,
            RecordStatus::Blocked => session.blocked += 1,
            RecordStatus::Pending | RecordStatus::Prompted => {}
        }
    }
    sessions
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Shown,
    Ignored,
    Blocked,
}

impl Filter {
    fn accepts(self, status: RecordStatus) -> bool {
        match self {
            Self::All => true,
            Self::Shown => matches!(status, RecordStatus::Adopted | RecordStatus::Rewritten),
            Self::Ignored => status == RecordStatus::Ignored,
            Self::Blocked => status == RecordStatus::Blocked,
        }
    }
}

/// 同一句话引出的全部互动。
#[derive(Clone, PartialEq)]
struct Group {
    heading: String,
    at: String,
    records: Vec<GenerationRecord>,
}

/// 按发生顺序分组；`records` 新的在前。
fn group(records: &[GenerationRecord], session: u64, filter: Filter) -> Vec<Group> {
    let mut groups: Vec<(u64, Group)> = Vec::new();
    let kept = records
        .iter()
        .rev()
        .filter(|record| record.session == session && filter.accepts(record.status));
    for record in kept {
        match groups.last_mut() {
            // 旧记录没有话轮，各自成组。
            Some((turn, group)) if *turn == record.turn && record.turn != 0 => {
                group.records.push(record.clone());
            }
            _ => groups.push((
                record.turn,
                Group {
                    heading: if record.quote.is_empty() {
                        record.trigger_reason.clone()
                    } else {
                        record.quote.clone()
                    },
                    // `12-23 20:41:13` → `20:41`，旧记录保留日期。
                    at: match record.happened_at.get(6..11) {
                        Some(time) if session != 0 => time.to_string(),
                        _ => record.happened_at.clone(),
                    },
                    records: vec![record.clone()],
                },
            )),
        }
    }
    groups.into_iter().map(|(_, group)| group).collect()
}

pub fn view(ui: Ui, id: Option<u64>) -> AnyView {
    let Some(id) = id else {
        return page(
            "场次".to_string(),
            String::new(),
            (),
            empty_state("还没有互动记录")
                .message("直播中生成的每条互动都会按场次留在这里，最多保留 200 条。".to_string()),
        )
        .into_any();
    };
    let filter = signal(Filter::All);
    let sessions = computed(move || ui.records.with(|records| summarize(records)));
    let summary = move || {
        sessions.with(|sessions| {
            let session = sessions.iter().find(|session| session.id == id);
            session.map_or_else(String::new, |session| {
                format!(
                    "上屏 {} 条（改写 {}）· 忽略 {} · 拦截 {}",
                    session.shown, session.rewritten, session.ignored, session.blocked
                )
            })
        })
    };
    let groups = computed(move || ui.records.with(|records| group(records, id, filter.get())));
    let picker = select()
        .label(Some(Arc::from("选择场次")))
        .options(move || {
            sessions.with(|sessions| {
                let option = |session: &SessionSummary| {
                    let label = format!("{} · {} 条", session.name, session.total);
                    SelectOption::new(session.id.to_string(), label)
                };
                sessions.iter().map(option).collect::<Vec<_>>()
            })
        })
        .model(signal(Some(Arc::<str>::from(id.to_string()))))
        .on(move |event: &SelectChanged| {
            if let Ok(id) = event.value.parse() {
                ui.send(Msg::Open(Page::Manage(Place::Session(Some(id)))));
            }
        })
        .width(Some(LengthSpec::Px(200.0)));
    page(
        "场次".to_string(),
        summary,
        (
            picker,
            press(action("清空"), ui, || Msg::AskRemoval(Removal::Records)),
        ),
        (
            row_of(SpacingStep::Sm).children(choices(
                &[
                    (Filter::All, "全部"),
                    (Filter::Shown, "已上屏"),
                    (Filter::Ignored, "已忽略"),
                    (Filter::Blocked, "已拦截"),
                ],
                move || filter.get(),
                move |next| filter.set(next),
            )),
            (move || groups.with(Vec::is_empty)).then_show(|| note("这一类没有记录。")),
            groups
                .each(
                    |group| {
                        let ids = group.records.iter();
                        ids.map(|record| (record.id.clone(), record.status.label()))
                            .collect::<Vec<_>>()
                    },
                    |group| group_view(&group),
                )
                .gap(12.0),
        ),
    )
    .into_any()
}

fn group_view(group: &Group) -> impl IntoView + use<> {
    let rows: Vec<_> = group.records.iter().map(record_row).collect();
    plate().children(
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Fill)
                .gap_step(SpacingStep::Lg)
                .align(AlignSpec::Start),
        )
        .children((
            note(group.at.clone())
                .min_width(Some(LengthSpec::Px(44.0)))
                .flex_shrink(Some(0.0)),
            grow_col(SpacingStep::Md).children((
                styled(
                    group.heading.clone(),
                    TypeRole::CardTitle,
                    TextWeight::Semibold,
                    SemanticColorRole::Text,
                ),
                col(SpacingStep::Md).children(rows),
            )),
        )),
    )
}

fn record_row(record: &GenerationRecord) -> impl IntoView + use<> {
    let tone = match record.status {
        RecordStatus::Adopted | RecordStatus::Rewritten => StatusTone::Success,
        RecordStatus::Blocked => StatusTone::Danger,
        RecordStatus::Pending => StatusTone::Info,
        RecordStatus::Ignored | RecordStatus::Prompted => StatusTone::Neutral,
    };
    let mut detail = vec![
        record.audience_name.clone(),
        record.audience_group_name.clone(),
    ];
    if record.kind != InteractionKind::Danmaku {
        detail.push(record.kind.label().into());
    }
    detail.push(record.note.clone());
    detail.retain(|part| !part.is_empty());
    row_of(SpacingStep::Md).children((
        avatar(&record.audience_name, false),
        grow_col(SpacingStep::Xxs)
            .children((body(record.content.clone()), note(detail.join(" · ")))),
        status_badge(record.status.label()).tone(tone),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(id: &str, session: u64, turn: u64, status: RecordStatus) -> GenerationRecord {
        GenerationRecord {
            id: id.into(),
            happened_at: "12-23 20:41:13".into(),
            kind: InteractionKind::Danmaku,
            content: id.into(),
            audience_name: "青柚加冰".into(),
            audience_group_name: "路人组".into(),
            trigger_reason: "主播语音".into(),
            status,
            risk_tags: vec![],
            similarity: 0,
            note: String::new(),
            demo: false,
            session,
            turn,
            quote: String::new(),
        }
    }

    #[test]
    fn records_split_into_sessions_and_turns() {
        let records = [
            record("d", 9, 2, RecordStatus::Rewritten),
            record("c", 9, 1, RecordStatus::Blocked),
            record("b", 9, 1, RecordStatus::Adopted),
            record("a", 0, 0, RecordStatus::Ignored),
            record("0", 0, 0, RecordStatus::Ignored),
        ];
        let sessions = summarize(&records);
        assert_eq!(sessions.len(), 2);
        assert_eq!((sessions[0].id, sessions[0].total), (9, 3));
        assert_eq!((sessions[0].shown, sessions[0].blocked), (2, 1));

        let sizes = |session, filter| -> Vec<usize> {
            let groups = group(&records, session, filter);
            groups.iter().map(|group| group.records.len()).collect()
        };
        assert_eq!(sizes(9, Filter::All), [2, 1]);
        assert_eq!(sizes(9, Filter::Shown), [1, 1]);
        assert_eq!(sizes(0, Filter::All), [1, 1], "旧记录不合并");
        assert_eq!(group(&records, 9, Filter::All)[0].at, "20:41");
    }
}
