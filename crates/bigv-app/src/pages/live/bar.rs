//! 状态栏：左边是场次状态，右边是窗口和场次操作。正常的连接状态不占位置。

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::widgets::{note, press, row_of, styled};
use bigv_core::engine::Mode;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{El, IntoView, icon_button, status_dot, widget};
use nana_ui::runtime::{
    AlignSpec, Button, ControlSize, IconButton, LengthSpec, SemanticColorRole, Stack, StatusTone,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    let running = move || ui.session.get().is_some();
    let practising = move || {
        ui.session
            .get()
            .is_some_and(|session| session.mode == Mode::Practice)
    };
    strip().children((
        session(ui),
        widget(Stack::spacer()),
        icon_button(icons::BULB, "")
            .bind(move |button: &mut IconButton| {
                let on = ui.settings.with(|settings| settings.prompter_in_practice);
                button.kind = lit(on);
            })
            .label(move || {
                Arc::<str>::from(
                    if ui.settings.with(|settings| settings.prompter_in_practice) {
                        "收起提词板"
                    } else {
                        "练习时也看提词板"
                    },
                )
            })
            .on_activate(move || {
                ui.edit_settings(|settings| {
                    settings.prompter_in_practice = !settings.prompter_in_practice;
                });
            })
            .visible(practising),
        pin(ui),
        icon_button(icons::ARROWS_MINIMIZE, "收成窄窗，只看提词板")
            .on_activate(move || ui.send(Msg::SetCompact(true)))
            .visible(move || ui.prompting.with(Option::is_some)),
        controls(ui),
        press(small("结束", ButtonKind::Ghost), ui, || Msg::End).visible(running),
        icon_button(icons::SETTINGS, "管理：方案、练习记录、记忆和设置")
            .on_activate(move || ui.send(Msg::Open(Page::Manage(Place::Plan(None))))),
    ))
}

pub fn compact(ui: Ui) -> impl IntoView {
    strip().children((
        session(ui),
        widget(Stack::spacer()),
        pin(ui),
        controls(ui),
        icon_button(icons::ARROWS_MAXIMIZE, "恢复窗口")
            .on_activate(move || ui.send(Msg::SetCompact(false))),
    ))
}

fn strip() -> El<Stack> {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Xs)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .padding_step(SpacingStep::Xl, SpacingStep::Sm),
    )
}

fn lit(on: bool) -> ButtonKind {
    if on {
        ButtonKind::Selected
    } else {
        ButtonKind::Ghost
    }
}

fn small(label: &'static str, kind: ButtonKind) -> El<Button> {
    widget(Button::new(label).kind(kind).size(ControlSize::Small))
}

pub fn session_state(ui: Ui) -> (&'static str, StatusTone) {
    match ui.session.get() {
        None => ("未开始", StatusTone::Neutral),
        Some(session) if session.paused => ("已暂停", StatusTone::Warning),
        Some(session) if session.mode == Mode::Practice => ("练习中", StatusTone::Info),
        Some(_) => ("直播中", StatusTone::Success),
    }
}

fn session(ui: Ui) -> impl IntoView {
    row_of(SpacingStep::Sm)
        .width(None::<LengthSpec>)
        .flex_shrink(Some(0.0))
        .children((
            status_dot().tone(move || session_state(ui).1),
            styled(
                move || session_state(ui).0.to_string(),
                TypeRole::Body,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            ),
            // 练习像真的在播，不用时长催人。
            note(move || ui.elapsed.get()).visible(move || {
                ui.session
                    .get()
                    .is_some_and(|session| session.mode == Mode::Live)
            }),
        ))
}

fn pin(ui: Ui) -> impl IntoView {
    let on = move || ui.settings.with(|settings| settings.always_on_top);
    icon_button(icons::PIN, "")
        .bind(move |button: &mut IconButton| button.kind = lit(on()))
        .label(move || Arc::<str>::from(if on() { "取消置顶" } else { "窗口置顶" }))
        .on_activate(move || {
            ui.edit_settings(|settings| settings.always_on_top = !settings.always_on_top);
        })
}

fn controls(ui: Ui) -> impl IntoView {
    let running = move || ui.session.get().is_some_and(|session| !session.paused);
    let paused = move || ui.session.get().is_some_and(|session| session.paused);
    (
        press(small("继续", ButtonKind::Primary), ui, || {
            Msg::SetPaused(false)
        })
        .visible(paused),
        icon_button(icons::PLAYER_PAUSE, "暂停（P）")
            .on_activate(move || ui.send(Msg::SetPaused(true)))
            .visible(running),
    )
}
