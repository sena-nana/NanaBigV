//! 提词板：接下来 1 到 3 个方向，能直接说的话用大字。

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::{Prompting, Ui};
use crate::widgets::{action, col, note, press, row_of, styled, wrapping};
use bigv_core::prompter::{Direction, DirectionKind};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, ChipElExt, EachExt, IntoView, button, chip, computed, dynamic, spinner, status_badge,
    widget,
};
use nana_ui::runtime::{Button, LengthSpec, SemanticColorRole, Stack, StatusTone};
use nana_ui::theme::{RadiusTier, SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

/// 三个方向的高度都先占好，内容换了也不推动下面的弹幕。
const HEIGHT: f32 = 230.0;

/// `large` 用于直播，练习时小一号。
pub fn view(ui: Ui, large: bool) -> impl IntoView {
    let first = if large {
        TypeRole::Title
    } else {
        TypeRole::Heading
    };
    col(SpacingStep::Lg).children((
        header(ui),
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .min_height(LengthSpec::Px(if large { HEIGHT } else { 0.0 })),
        )
        .children(directions(ui, first)),
        topics(ui),
    ))
}

pub fn compact(ui: Ui) -> impl IntoView {
    col(SpacingStep::Md).children((header(ui), directions(ui, TypeRole::Heading)))
}

fn prompting(ui: Ui) -> Prompting {
    ui.prompting.get().unwrap_or_default()
}

fn header(ui: Ui) -> impl IntoView {
    row_of(SpacingStep::Sm).children((
        note(move || {
            let state = prompting(ui);
            if state.error.is_some() {
                "提词请求失败，会自动重试".into()
            } else if state.board.from_library {
                if ui.model_ready.get() {
                    "先看话题库，等你开口后更新".into()
                } else {
                    "没有配置模型，只显示话题库原文".into()
                }
            } else if state.board.current.is_empty() {
                "接下来可以".into()
            } else {
                format!("正在聊：{}", state.board.current)
            }
        })
        .flex_grow(Some(1.0))
        .flex_shrink(Some(1.0))
        .min_width(Some(LengthSpec::Px(0.0))),
        // 只是隐藏，宽度一直留着，按钮不会左右跳。
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(16.0))
                .height(LengthSpec::Px(16.0))
                .shrink(0.0),
        )
        .children(spinner().visible(move || prompting(ui).busy)),
        press(
            button("换一个（N）")
                .kind(ButtonKind::Primary)
                .bind(|button: &mut Button| button.icon = Some(icons::REFRESH))
                .disabled(move || ui.session.get().is_none_or(|session| session.paused)),
            ui,
            || Msg::NextDirection,
        ),
    ))
}

fn directions(ui: Ui, first: TypeRole) -> impl IntoView {
    let shown = computed(move || prompting(ui).board.directions);
    dynamic(shown, move |shown| {
        if shown.is_empty() {
            return empty(ui);
        }
        let rows: Vec<_> = shown
            .iter()
            .enumerate()
            .map(|(index, direction)| {
                direction_view(
                    direction,
                    if index == 0 {
                        first
                    } else {
                        TypeRole::CardTitle
                    },
                )
            })
            .collect();
        col(SpacingStep::Lg).children(rows).into_any()
    })
}

fn direction_view(direction: &Direction, size: TypeRole) -> impl IntoView + use<> {
    let tone = match direction.kind {
        DirectionKind::Reply => StatusTone::Success,
        DirectionKind::Extend => StatusTone::Neutral,
        DirectionKind::Switch => StatusTone::Info,
    };
    col(SpacingStep::Xs).children((
        row_of(SpacingStep::Sm).children((
            status_badge(direction.kind.label()).tone(tone),
            note(direction.about.clone())
                .flex_shrink(Some(1.0))
                .min_width(Some(LengthSpec::Px(0.0))),
        )),
        styled(
            direction.say.clone(),
            size,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        ),
    ))
}

fn empty(ui: Ui) -> AnyView {
    let has_topics = ui
        .config
        .with_untracked(|config| config.active_topics().next().is_some());
    let text = if has_topics {
        "话题库里的话题都讲过了。继续说，或点下面的标签重新拿出来。"
    } else {
        "当前方案没有选话题。先说说看，或去选几个备用话题。"
    };
    col(SpacingStep::Md)
        .children((
            note(text),
            (!has_topics).then(|| {
                press(action("去选话题"), ui, || {
                    Msg::Open(Page::Manage(Place::Plan(None)))
                })
            }),
        ))
        .into_any()
}

/// 本场的话题；点一下标记讲过，讲过的不再提示切换。
fn topics(ui: Ui) -> impl IntoView {
    let topics = computed(move || {
        ui.config.with(|config| {
            let topics = config.active_topics();
            topics
                .map(|topic| (topic.id.clone(), topic.title.clone()))
                .collect::<Vec<_>>()
        })
    });
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(SpacingStep::Sm)
            .align(nana_ui::runtime::AlignSpec::Center)
            .radius(RadiusTier::Md),
    )
    .visible(move || !topics.with(Vec::is_empty))
    .children((
        note("讲过就点一下").flex_shrink(Some(0.0)),
        topics
            .each(Clone::clone, move |(id, title)| {
                let topic = id.clone();
                chip(Arc::<str>::from(title))
                    .bind(move |chip| chip.selected = prompting(ui).covered.contains(&topic))
                    .on_activate(move || ui.send(Msg::ToggleCovered(id.clone())))
            })
            .container(
                wrapping(SpacingStep::Xs)
                    .width(None::<LengthSpec>)
                    .flex_shrink(Some(1.0)),
            ),
    ))
}
