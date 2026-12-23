//! 所有方案共用的素材：观众组、话题卡、梗库和直播大纲。

use super::{Place, add_group, add_topic, form, groups, or_unnamed, topics};
use crate::ui::Ui;
use crate::widgets::{action, block, grid, note, page_heading, paragraph, words, wrapping};
use bigv_core::config::{LiveAssistConfig, TopicStage};
use nana_ui::runtime::view::{AnyView, ChipElExt, EachExt, IntoView, Signal, chip, computed};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

/// 一类素材：上面一排标签选择，下面编辑选中的一项。
#[derive(Clone, Copy)]
pub struct Catalog {
    title: &'static str,
    summary: &'static str,
    add_label: &'static str,
    /// (id, 名称)
    entries: fn(&LiveAssistConfig) -> Vec<(String, String)>,
    /// 新建一项并加入当前方案。
    add: fn(Ui, Signal<Place>, String),
    open: fn(Option<String>) -> Place,
    editor: fn(Ui, &str) -> AnyView,
}

pub const GROUPS: Catalog = Catalog {
    title: "观众组",
    summary: "模拟观众的性格和说话方式。改动对所有方案生效。",
    add_label: "新建观众组",
    entries: |config| {
        let groups = config.audience_groups.iter();
        groups
            .map(|group| (group.id.clone(), or_unnamed(&group.name)))
            .collect()
    },
    add: add_group,
    open: Place::Groups,
    editor: groups::editor,
};

pub const TOPICS: Catalog = Catalog {
    title: "话题卡",
    summary: "给主播提词，也让弹幕围绕它提问。改动对所有方案生效。",
    add_label: "新建话题卡",
    entries: |config| {
        let topics = config.topic_cards.iter();
        topics
            .map(|topic| (topic.id.clone(), or_unnamed(&topic.title)))
            .collect()
    },
    add: |ui, place, plan| add_topic(ui, place, plan, TopicStage::Middle),
    open: Place::Topics,
    editor: topics::editor,
};

pub fn catalog(
    ui: Ui,
    place: Signal<Place>,
    catalog: Catalog,
    selected: Option<String>,
) -> impl IntoView {
    let entries = computed(move || ui.config.with(catalog.entries));
    let editor = match &selected {
        Some(id) => (catalog.editor)(ui, id),
        None => note("还没有内容，先新建一个。").into_any(),
    };
    (
        page_heading(
            catalog.title.to_string(),
            catalog.summary.to_string(),
            action(catalog.add_label).on_activate(move || {
                let plan = ui
                    .config
                    .with_untracked(|config| config.current_plan_id.clone());
                (catalog.add)(ui, place, plan);
            }),
        ),
        entries
            .each(Clone::clone, move |(id, title)| {
                let on = selected.as_ref() == Some(&id);
                chip(Arc::<str>::from(title))
                    .bind(move |chip| chip.selected = on)
                    .on_activate(move || place.set((catalog.open)(Some(id.clone()))))
            })
            .container(wrapping(SpacingStep::Sm)),
        editor,
    )
}

pub fn memes(ui: Ui) -> impl IntoView {
    let library = ui
        .config
        .with_untracked(|config| config.meme_library.clone());
    (
        page_heading(
            "梗库".to_string(),
            "只有“知道什么”选了“熟悉房间梗”的观众组会用到。".to_string(),
            (),
        ),
        grid(320.0).children((
            block(
                "房间梗",
                words(
                    &library.room_memes,
                    "添加一个梗，回车确认",
                    move |items| {
                        ui.edit_config(|config| config.meme_library.room_memes = items);
                    },
                ),
            ),
            block(
                "主播口头禅",
                words(
                    &library.catchphrases,
                    "添加口头禅，回车确认",
                    move |items| {
                        ui.edit_config(|config| config.meme_library.catchphrases = items);
                    },
                ),
            ),
            block(
                "粉丝称呼",
                words(
                    &library.fan_names,
                    "添加称呼，回车确认",
                    move |items| {
                        ui.edit_config(|config| config.meme_library.fan_names = items);
                    },
                ),
            ),
            block(
                "停用的梗（命中即拦截）",
                words(
                    &library.disabled_memes,
                    "添加停用的梗，回车确认",
                    move |items| {
                        ui.edit_config(|config| config.meme_library.disabled_memes = items);
                    },
                ),
            ),
        )),
    )
}

pub fn outline(ui: Ui) -> impl IntoView {
    let outline = ui.config.with_untracked(|config| config.outline.clone());
    (
        page_heading(
            "直播大纲".to_string(),
            "写给模型看的流程，让互动贴着节目走。".to_string(),
            (),
        ),
        form().children((
            block(
                "开场",
                paragraph(outline.opening, "先说什么", move |text| {
                    ui.edit_config(|config| config.outline.opening = text);
                }),
            ),
            block(
                "主要内容",
                paragraph(outline.main_content, "中间播什么", move |text| {
                    ui.edit_config(|config| config.outline.main_content = text);
                }),
            ),
            block(
                "收尾",
                paragraph(outline.closing, "怎么结束", move |text| {
                    ui.edit_config(|config| config.outline.closing = text);
                }),
            ),
            block(
                "互动点",
                words(
                    &outline.interaction_points,
                    "例如：投票选地图，回车添加",
                    move |items| {
                        ui.edit_config(|config| config.outline.interaction_points = items);
                    },
                ),
            ),
            block(
                "禁止跑偏（命中即拦截）",
                words(
                    &outline.forbidden_detours,
                    "添加词语，回车确认",
                    move |items| {
                        ui.edit_config(|config| config.outline.forbidden_detours = items);
                    },
                ),
            ),
        )),
    )
}
