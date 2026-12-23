//! 复盘：互动记录与长期记忆。

use crate::model::{Msg, Removal};
use crate::shell::page_heading;
use crate::ui::Ui;
use crate::widgets::{
    action, body, choices, col, grow_col, line_input, lines, note, paragraph, press, row_of,
    scroll, section, setting, tall,
};
use bigv_core::config::{GenerationRecord, RecordStatus};
use bigv_core::memory::{HostProfile, MemoryWriteRecord};
use bigv_core::planner::InteractionKind;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, IntoView, WhenExt, button, computed, dynamic, empty_state, icon_button,
    settings_group, signal, status_badge, text_input, widget,
};
use nana_ui::runtime::{LengthSpec, SemanticColorRole, Stack, StatusTone, TextSubmitted};
use nana_ui::theme::{RadiusTier, SpacingRole, SpacingStep};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Records,
    Memory,
}

pub fn view(ui: Ui) -> impl IntoView {
    let tab = signal(Tab::Records);
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(20.0),
    )
    .children((
        page_heading(
            "复盘",
            choices(
                &[(Tab::Records, "互动记录"), (Tab::Memory, "长期记忆")],
                move || tab.get(),
                move |next| tab.set(next),
            ),
        ),
        dynamic(tab, move |tab| match tab {
            Tab::Records => records(ui).into_any(),
            Tab::Memory => scroll(memory(ui)).into_any(),
        }),
    ))
}

// ---- 互动记录 ----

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

fn records(ui: Ui) -> impl IntoView {
    let filter = signal(Filter::All);
    let rows = computed(move || {
        let filter = filter.get();
        ui.records.with(|records| {
            records
                .iter()
                .filter(|record| filter.accepts(record.status))
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Lg)
            .min_height(LengthSpec::Px(0.0)),
    )
    .children((
        row_of(SpacingStep::Md).children((
            choices(
                &[
                    (Filter::All, "全部"),
                    (Filter::Shown, "已上屏"),
                    (Filter::Ignored, "已忽略"),
                    (Filter::Blocked, "已拦截"),
                ],
                move || filter.get(),
                move |next| filter.set(next),
            ),
            note(move || format!("{} 条", rows.with(Vec::len))),
            widget(Stack::spacer()),
            press(
                action("清空记录").disabled(move || ui.records.with(Vec::is_empty)),
                ui,
                || Msg::AskRemoval(Removal::Records),
            ),
        )),
        (move || rows.with(Vec::is_empty)).then_show(|| {
            empty_state("没有记录")
                .message("直播中生成的每条互动都会留在这里，最多保留 200 条。".to_string())
        }),
        scroll(
            rows.each(
                |record| (record.id.clone(), record.status.label()),
                |record| record_row(&record),
            )
            .gap(8.0),
        ),
    ))
}

fn record_row(record: &GenerationRecord) -> impl IntoView + use<> {
    let tone = match record.status {
        RecordStatus::Adopted | RecordStatus::Rewritten => StatusTone::Success,
        RecordStatus::Blocked => StatusTone::Danger,
        RecordStatus::Pending => StatusTone::Info,
        RecordStatus::Ignored | RecordStatus::Prompted => StatusTone::Neutral,
    };
    let mut detail = vec![
        record.happened_at.clone(),
        record.audience_name.clone(),
        record.audience_group_name.clone(),
        record.trigger_reason.clone(),
    ];
    if record.kind != InteractionKind::Danmaku {
        detail.push(record.kind.label().into());
    }
    if record.demo {
        detail.push("演练".into());
    }
    detail.push(record.note.clone());
    detail.retain(|part| !part.is_empty());
    block().children(
        row_of(SpacingStep::Md).children((
            grow_col(SpacingStep::Xs)
                .children((body(record.content.clone()), note(detail.join(" · ")))),
            status_badge(record.status.label()).tone(tone),
        )),
    )
}

fn block() -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .padding_step(SpacingStep::Xl, SpacingStep::Md)
            .surface(SemanticColorRole::Surface)
            .radius(RadiusTier::Md),
    )
}

// ---- 长期记忆 ----

fn memory(ui: Ui) -> impl IntoView {
    widget(
        Stack::column(0.0)
            .gap_step(SpacingRole::GroupInPage)
            .width(LengthSpec::Fill)
            .max_width(760.0)
            .with_layout(|layout| layout.padding_bottom = Some(LengthSpec::Px(24.0))),
    )
    .children((
        (move || !ui.quarantined.with(Vec::is_empty)).then_show(move || {
            col(SpacingStep::Md).children((
                section("等你确认"),
                note("由单场表现归纳而来，确认后才会写入观众画像。"),
                ui.quarantined
                    .each(
                        |record| record.id.clone(),
                        move |record| quarantined_row(ui, &record),
                    )
                    .gap(8.0),
            ))
        }),
        host(ui),
        entries(
            ui,
            "主播设定补充",
            "例如：左撇子、周三休息",
            |ui| {
                ui.memory.with(|memory| {
                    let records = memory.host_profile.memories.iter();
                    records
                        .map(|record| {
                            (
                                record.id.clone(),
                                record.summary.clone(),
                                record.updated_at.clone(),
                            )
                        })
                        .collect()
                })
            },
            Some(Msg::AddHostMemory),
        ),
        entries(
            ui,
            "长期互动事实",
            "例如：每周五固定联动",
            |ui| {
                ui.memory.with(|memory| {
                    let records = memory.long_term_facts.iter();
                    records
                        .map(|record| {
                            (
                                record.id.clone(),
                                record.summary.clone(),
                                record.updated_at.clone(),
                            )
                        })
                        .collect()
                })
            },
            Some(Msg::AddFact),
        ),
        entries(
            ui,
            "观众画像",
            "直播时在“已上屏”里点“记为熟客”添加。",
            |ui| {
                ui.memory.with(|memory| {
                    let profiles = memory.audience_profiles.iter();
                    profiles
                        .map(|profile| {
                            let known: Vec<_> = std::iter::once(profile.summary.as_str())
                                .chain(
                                    profile
                                        .memories
                                        .iter()
                                        .map(|record| record.summary.as_str()),
                                )
                                .filter(|part| !part.is_empty())
                                .collect();
                            (profile.id.clone(), profile.name.clone(), known.join("；"))
                        })
                        .collect()
                })
            },
            None,
        ),
        entries(
            ui,
            "场次摘要",
            "每场直播结束时自动写入；演练不写。",
            |ui| {
                ui.memory.with(|memory| {
                    let recaps = memory.session_recaps.iter();
                    recaps
                        .map(|recap| {
                            let detail = format!("{} · {}", recap.date_label, recap.title);
                            (recap.id.clone(), recap.summary.clone(), detail)
                        })
                        .collect()
                })
            },
            None,
        ),
    ))
}

fn quarantined_row(ui: Ui, record: &MemoryWriteRecord) -> impl IntoView + use<> {
    let resolve = |accept| {
        let id = record.id.clone();
        move || Msg::ResolveMemory {
            id: id.clone(),
            accept,
        }
    };
    block().children(row_of(SpacingStep::Sm).children((
        grow_col(SpacingStep::Xs).children((
            body(record.summary.clone()),
            note(record.updated_at.clone()),
        )),
        press(button("确认").kind(ButtonKind::Primary), ui, resolve(true)),
        press(action("丢弃"), ui, resolve(false)),
    )))
}

fn host(ui: Ui) -> impl IntoView {
    let profile = ui
        .memory
        .with_untracked(|memory| memory.host_profile.clone());
    macro_rules! set {
        ($field:ident) => {
            move |value| {
                ui.edit_memory(move |memory| {
                    let profile: &mut HostProfile = &mut memory.host_profile;
                    profile.$field = value;
                });
            }
        };
    }
    settings_group(
        Some("主播设定".into()),
        vec![
            setting(
                "主播名字",
                "",
                line_input(profile.streamer_name, "", set!(streamer_name)),
            ),
            tall(
                "人设",
                "",
                paragraph(profile.persona_summary, "", set!(persona_summary)),
            ),
            tall(
                "说话风格",
                "",
                paragraph(profile.language_style, "", set!(language_style)),
            ),
            tall(
                "常聊话题",
                "每行一个",
                lines(&profile.stable_topics, "", set!(stable_topics)),
            ),
            tall(
                "不想被问到",
                "每行一个，要求模型避开",
                lines(&profile.taboo_topics, "", set!(taboo_topics)),
            ),
        ],
    )
}

/// 一层记忆的列表。`add` 为空表示不能手动添加，此时 `hint` 说明它从哪里来。
fn entries(
    ui: Ui,
    title: &'static str,
    hint: &'static str,
    items: fn(Ui) -> Vec<(String, String, String)>,
    add: Option<fn(String) -> Msg>,
) -> impl IntoView {
    let items = computed(move || items(ui));
    let draft = signal(String::new());
    col(SpacingStep::Md).children((
        section(title),
        add.map(|add| {
            text_input()
                .label(Some(Arc::from(title)))
                .placeholder(Arc::from(format!("{hint}，回车添加")))
                .model(draft)
                .on_submit(move |event: &TextSubmitted| {
                    let text = event.value.to_string();
                    if !text.trim().is_empty() {
                        ui.send(add(text));
                        draft.set(String::new());
                    }
                })
                .width(Some(LengthSpec::Fill))
        }),
        add.is_none().then(|| note(hint)),
        items
            .each(
                |item| item.clone(),
                move |(id, summary, detail)| {
                    block().children(row_of(SpacingStep::Sm).children(
                        (
                            grow_col(SpacingStep::Xs).children((body(summary), note(detail))),
                            icon_button(icons::TRASH, "删除").compact(true).on_activate(
                                move || {
                                    ui.send(Msg::AskRemoval(Removal::Memory(id.clone())));
                                },
                            ),
                        ),
                    ))
                },
            )
            .gap(8.0),
    ))
}
