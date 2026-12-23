//! 顶栏：页面切换和直播状态，任何页面都看得到；直播控制只在直播页出现。

use crate::model::Msg;
use crate::ui::{Page, Ui};
use crate::widgets::{action, choices, note, press, row_of, styled};
use bigv_core::config::OutputMode;
use nana_ui::ButtonKind;
use nana_ui::runtime::view::{IntoView, WhenExt, button, status_badge, widget};
use nana_ui::runtime::{AlignSpec, LengthSpec, SemanticColorRole, Stack, StatusTone};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

const PAGES: [(Page, &str); 4] = [
    (Page::Live, "直播"),
    (Page::Prepare, "准备"),
    (Page::Review, "复盘"),
    (Page::Settings, "设置"),
];

pub fn view(ui: Ui) -> impl IntoView {
    let pages: Vec<_> = PAGES
        .into_iter()
        .map(|(page, label)| {
            press(
                button(label).kind(move || {
                    if ui.page.get() == page {
                        ButtonKind::Selected
                    } else {
                        ButtonKind::Ghost
                    }
                }),
                ui,
                move || Msg::Open(page),
            )
        })
        .collect();
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Xxl)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .padding_step(SpacingStep::Xl, SpacingStep::Md),
    )
    .children((
        styled(
            "NaNaBigV".to_string(),
            TypeRole::Section,
            TextWeight::Bold,
            SemanticColorRole::Text,
        ),
        widget(Stack::row(0.0).gap_step(SpacingStep::Xxs)).children(pages),
        widget(Stack::spacer()),
        session(ui),
        (move || ui.page.get() == Page::Live).then_show(move || controls(ui)),
    ))
}

fn session(ui: Ui) -> impl IntoView {
    let state = move || match ui.session.get() {
        None => ("未开播", StatusTone::Neutral),
        Some(session) if session.paused => ("已暂停", StatusTone::Warning),
        Some(session) if session.demo => ("演练中", StatusTone::Info),
        Some(_) => ("直播中", StatusTone::Success),
    };
    let quiet = move || {
        let talking = ui.session.get().is_some_and(|session| !session.paused);
        talking && ui.silence.get() >= 10
    };
    row_of(SpacingStep::Md).width(None::<LengthSpec>).children((
        note(move || format!("安静 {} 秒", ui.silence.get())).visible(quiet),
        styled(
            ui.elapsed,
            TypeRole::Section,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        )
        .visible(move || ui.session.get().is_some()),
        status_badge(move || Arc::from(state().0)).tone(move || state().1),
    ))
}

fn controls(ui: Ui) -> impl IntoView {
    let live = move || ui.session.get().is_some();
    let paused = move || ui.session.get().is_some_and(|session| session.paused);
    row_of(SpacingStep::Sm).width(None::<LengthSpec>).children((
        choices(
            &OutputMode::ALL.map(|mode| (mode, mode.label())),
            move || ui.config.with(|config| config.safety.output_mode),
            move |mode| ui.edit_config(move |config| config.safety.output_mode = mode),
        ),
        press(button("开始直播").kind(ButtonKind::Primary), ui, || {
            Msg::StartLive
        })
        // 时间线为空时，开播按钮在页面中央。
        .visible(move || !live() && !ui.turns.with(Vec::is_empty)),
        press(action("暂停"), ui, || Msg::SetPaused(true)).visible(move || live() && !paused()),
        press(button("继续").kind(ButtonKind::Primary), ui, || {
            Msg::SetPaused(false)
        })
        .visible(paused),
        press(action("结束"), ui, || Msg::EndLive).visible(live),
    ))
}
