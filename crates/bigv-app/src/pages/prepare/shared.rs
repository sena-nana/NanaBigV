//! 所有方案共用的素材：观众组、话题库和梗库。

use super::{
    add_group, add_topic, form, groups as group_form, open, or_unnamed, topics as topic_form,
};
use crate::navigation::Place;
use crate::ui::Ui;
use crate::widgets::{action, block, grid, note, page, plate, words, wrapping};
use bigv_core::config::{LiveAssistConfig, TopicStage};
use nana_ui::runtime::view::{AnyView, ChipElExt, EachExt, IntoView, chip, computed};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

/// 一类素材：上面一排标签选择，下面编辑选中的一项。
#[derive(Clone, Copy)]
struct Catalog {
    title: &'static str,
    summary: &'static str,
    add_label: &'static str,
    /// (id, 名称)
    entries: fn(&LiveAssistConfig) -> Vec<(String, String)>,
    /// 新建一项并加入当前方案。
    add: fn(Ui, String),
    open: fn(Option<String>) -> Place,
    editor: fn(Ui, &str) -> AnyView,
}

const GROUPS: Catalog = Catalog {
    title: "观众组",
    summary: "练习时谁来看、什么性格、怎么说话。改动对所有方案生效。",
    add_label: "新建观众组",
    entries: |config| {
        let groups = config.audience_groups.iter();
        groups
            .map(|group| (group.id.clone(), or_unnamed(&group.name)))
            .collect()
    },
    add: add_group,
    open: Place::Groups,
    editor: group_form::editor,
};

const TOPICS: Catalog = Catalog {
    title: "话题库",
    summary: "备用的话题和故事，提词板从方案选中的话题里挑。改动对所有方案生效。",
    add_label: "新建话题",
    entries: |config| {
        let topics = config.topic_cards.iter();
        topics
            .map(|topic| (topic.id.clone(), or_unnamed(&topic.title)))
            .collect()
    },
    add: |ui, plan| add_topic(ui, plan, TopicStage::Middle),
    open: Place::Topics,
    editor: topic_form::editor,
};

pub fn groups(ui: Ui, selected: Option<String>) -> AnyView {
    catalog(ui, GROUPS, selected).into_any()
}

pub fn topics(ui: Ui, selected: Option<String>) -> AnyView {
    catalog(ui, TOPICS, selected).into_any()
}

fn catalog(ui: Ui, catalog: Catalog, selected: Option<String>) -> impl IntoView {
    let entries = computed(move || ui.config.with(catalog.entries));
    let editor = match &selected {
        Some(id) => (catalog.editor)(ui, id),
        None => note("还没有内容，先新建一个。").into_any(),
    };
    let add = action(catalog.add_label).on_activate(move || {
        let plan = ui
            .config
            .with_untracked(|config| config.current_plan_id.clone());
        (catalog.add)(ui, plan);
    });
    page(
        catalog.title.to_string(),
        catalog.summary.to_string(),
        add,
        (
            entries
                .each(Clone::clone, move |(id, title)| {
                    let on = selected.as_ref() == Some(&id);
                    chip(Arc::<str>::from(title))
                        .bind(move |chip| chip.selected = on)
                        .on_activate(move || open(ui, (catalog.open)(Some(id.clone()))))
                })
                .container(wrapping(SpacingStep::Xs)),
            editor,
        ),
    )
}

/// 梗库：熟悉房间的观众才知道的背景。
pub fn script(ui: Ui) -> AnyView {
    page(
        "梗库".to_string(),
        "对所有方案生效。只有“知道什么”选了“熟悉房间梗”的观众组会用到。".to_string(),
        (),
        form().children(plate().children(memes(ui))),
    )
    .into_any()
}

fn memes(ui: Ui) -> impl IntoView {
    let library = ui
        .config
        .with_untracked(|config| config.meme_library.clone());
    grid(240.0).children((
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
    ))
}
