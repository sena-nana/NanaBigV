//! 长期记忆：四层分开看，等待确认的单独一栏。

use crate::model::{Msg, Removal};
use crate::navigation::{Layer, Page, Place};
use crate::ui::Ui;
use crate::widgets::{
    action, block, body, col, grow_col, line_input, note, page, paragraph, plate, press, row_of,
    setting, tall, words, wrapping,
};
use bigv_core::memory::{HostProfile, MemoryWriteRecord};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::LengthSpec;
use nana_ui::runtime::TextSubmitted;
use nana_ui::runtime::view::{
    AnyView, ChipElExt, EachExt, IntoView, WhenExt, button, chip, computed, icon_button,
    settings_group, signal, text_input,
};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

impl Layer {
    const ALL: [Self; 5] = [
        Self::Waiting,
        Self::Host,
        Self::Facts,
        Self::Audiences,
        Self::Recaps,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::Waiting => "等你确认",
            Self::Host => "主播设定",
            Self::Facts => "长期互动事实",
            Self::Audiences => "观众画像",
            Self::Recaps => "场次摘要",
        }
    }

    fn summary(self) -> &'static str {
        match self {
            Self::Waiting => "旧版从单场表现归纳的内容，确认后才会写入观众画像。现在不再自动归纳。",
            Self::Host => "你是谁、怎么说话、常聊什么，熟悉你的观众和提词板会参考。",
            Self::Facts => "长期成立的约定和事实。",
            Self::Audiences => "记住的 Agent 观众，之后的练习会再出现。不记录真实观众。",
            Self::Recaps => "每场直播结束时写入时长和聊过的话题；练习不写。",
        }
    }

    /// 分段标签上的条数。
    fn count(self, ui: Ui) -> usize {
        match self {
            Self::Waiting => ui.quarantined.with(Vec::len),
            Self::Host => 0,
            Self::Facts => ui.memory.with(|memory| memory.long_term_facts.len()),
            Self::Audiences => ui.memory.with(|memory| memory.audience_profiles.len()),
            Self::Recaps => ui.memory.with(|memory| memory.session_recaps.len()),
        }
    }
}

pub fn view(ui: Ui, layer: Layer) -> AnyView {
    let content = match layer {
        Layer::Waiting => waiting(ui).into_any(),
        Layer::Host => (
            host_profile(ui),
            block(
                "补充",
                entries(
                    ui,
                    "主播设定补充",
                    "例如：左撇子、周三休息",
                    host_notes,
                    Some(Msg::AddHostMemory),
                ),
            ),
        )
            .into_any(),
        Layer::Facts => entries(
            ui,
            "长期互动事实",
            "例如：每周五固定联动",
            facts,
            Some(Msg::AddFact),
        )
        .into_any(),
        Layer::Audiences => entries(
            ui,
            "观众画像",
            "还没有熟客。练习时点弹幕旁的“记为熟客”添加。",
            audiences,
            None,
        )
        .into_any(),
        Layer::Recaps => entries(ui, "场次摘要", "还没有结束过正式直播。", recaps, None).into_any(),
    };
    page(
        "长期记忆".to_string(),
        layer.summary().to_string(),
        (),
        (layers(ui, layer), content),
    )
    .into_any()
}

fn layers(ui: Ui, shown: Layer) -> impl IntoView {
    // 没有旧版留下的待确认内容时，不显示那一栏。
    let waiting = move || ui.quarantined.with(|records| !records.is_empty());
    let chips: Vec<_> = Layer::ALL
        .into_iter()
        .map(|layer| {
            chip(Arc::<str>::from(layer.label()))
                .bind(move |chip| {
                    chip.selected = layer == shown;
                    chip.label = match layer.count(ui) {
                        0 => layer.label().into(),
                        count => format!("{} {count}", layer.label()).into(),
                    };
                })
                .on_activate(move || ui.send(Msg::Open(Page::Manage(Place::Memory(layer)))))
                .visible(move || layer != Layer::Waiting || shown == layer || waiting())
        })
        .collect();
    wrapping(SpacingStep::Xs).children(chips)
}

fn waiting(ui: Ui) -> impl IntoView {
    col(SpacingStep::Md).children((
        ui.quarantined
            .map(Vec::is_empty)
            .then_show(|| note("现在没有需要确认的内容。")),
        ui.quarantined
            .each(
                |record| record.id.clone(),
                move |record| quarantined_row(ui, &record),
            )
            .gap(8.0),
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
    plate().children(row_of(SpacingStep::Sm).children((
        grow_col(SpacingStep::Xs).children((
            body(record.summary.clone()),
            note(record.updated_at.clone()),
        )),
        press(button("确认").kind(ButtonKind::Primary), ui, resolve(true)),
        press(action("丢弃"), ui, resolve(false)),
    )))
}

fn host_profile(ui: Ui) -> impl IntoView {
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
        None,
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
                "",
                words(&profile.stable_topics, "回车添加", set!(stable_topics)),
            ),
            tall(
                "不想被问到",
                "命中即拦截",
                words(&profile.taboo_topics, "回车添加", set!(taboo_topics)),
            ),
        ],
    )
}

/// (id, 内容, 说明)
fn host_notes(ui: Ui) -> Vec<(String, String, String)> {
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
}

/// (id, 内容, 说明)
fn facts(ui: Ui) -> Vec<(String, String, String)> {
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
}

/// (id, 内容, 说明)
fn audiences(ui: Ui) -> Vec<(String, String, String)> {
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
}

/// (id, 内容, 说明)
fn recaps(ui: Ui) -> Vec<(String, String, String)> {
    ui.memory.with(|memory| {
        let recaps = memory.session_recaps.iter();
        recaps
            .map(|recap| {
                let detail = format!("{} · {}", recap.date_label, recap.title);
                (recap.id.clone(), recap.summary.clone(), detail)
            })
            .collect()
    })
}

/// 一层记忆的列表。`add` 为空表示不能手动添加，此时 `hint` 说明它从哪里来。
fn entries(
    ui: Ui,
    label: &'static str,
    hint: &'static str,
    items: fn(Ui) -> Vec<(String, String, String)>,
    add: Option<fn(String) -> Msg>,
) -> impl IntoView {
    let items = computed(move || items(ui));
    let draft = signal(String::new());
    col(SpacingStep::Md).children((
        add.map(|add| {
            text_input()
                .label(Some(Arc::from(label)))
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
        (move || items.with(Vec::is_empty)).then_show(move || {
            note(
                if add.is_some() {
                    "还没有内容。"
                } else {
                    hint
                }
                .to_string(),
            )
        }),
        items
            .each(
                |item| item.clone(),
                move |(id, summary, detail)| {
                    plate().children(row_of(SpacingStep::Sm).children(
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
