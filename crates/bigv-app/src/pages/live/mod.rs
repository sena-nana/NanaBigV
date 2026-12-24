//! 直播台：没开始时选练习还是直播，开始后是对应的画面。

mod bar;
mod board;
mod composer;
mod guide;
mod home;
mod notices;
mod stream;

use crate::ui::Ui;
use bigv_core::engine::Mode;
use nana_ui::runtime::view::{IntoView, computed, divider, dynamic, widget};
use nana_ui::runtime::{AlignSpec, LengthSpec, SemanticColorRole, Stack};
use nana_ui::theme::{RadiusTier, SpacingStep};

pub use bar::session_state;

/// 窗口再宽，一列也只到这里：太宽了不好扫读。
const COLUMN: f32 = 860.0;

pub fn view(ui: Ui) -> impl IntoView {
    let mode = computed(move || ui.session.get().map(|session| session.mode));
    widget(Stack::fill_column(0.0).min_height(LengthSpec::Px(0.0))).children((
        bar::view(ui),
        divider(),
        notices::view(ui),
        dynamic(mode, move |mode| match mode {
            None => home::view(ui).into_any(),
            Some(Mode::Practice) => practice(ui).into_any(),
            Some(Mode::Live) => live(ui).into_any(),
        }),
    ))
}

/// 练习：弹幕占主要位置，提词板打开时在上面。
fn practice(ui: Ui) -> impl IntoView {
    let prompting = computed(move || ui.prompting.with(Option::is_some));
    fill().children((
        dynamic(prompting, move |on| {
            if *on {
                (centered(padded(board::view(ui, false))), divider()).into_any()
            } else {
                ().into_any()
            }
        }),
        stream::practice(ui),
        centered(padded(composer::view(ui))),
    ))
}

/// 直播：提词板占主要位置，真实弹幕在下面。
fn live(ui: Ui) -> impl IntoView {
    fill().children((
        centered(padded(board::view(ui, true))),
        divider(),
        stream::live(ui),
        centered(padded(composer::view(ui))),
    ))
}

/// 窄窗：只有提词板和最少的操作，可以放在游戏旁边。
pub fn compact(ui: Ui) -> impl IntoView {
    widget(
        Stack::fill_column(0.0)
            .min_height(LengthSpec::Px(0.0))
            .surface(SemanticColorRole::Surface),
    )
    .children((
        bar::compact(ui),
        divider(),
        crate::widgets::scroll(padded(board::compact(ui))),
    ))
}

fn fill() -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::fill_column(0.0)
            .min_height(LengthSpec::Px(0.0))
            .shrink(1.0),
    )
}

fn padded(content: impl IntoView) -> impl IntoView {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .padding_step(SpacingStep::Xl, SpacingStep::Xl),
    )
    .children(content)
}

/// 居中、限宽的一段。
fn centered(content: impl IntoView) -> impl IntoView {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .align(AlignSpec::Center),
    )
    .children(
        widget(Stack::column(0.0).width(LengthSpec::Fill).max_width(COLUMN)).children(content),
    )
}

/// 抬起的卡片。
fn floating(edge: SemanticColorRole) -> Stack {
    Stack::column(0.0)
        .width(LengthSpec::Fill)
        .shrink(0.0)
        .surface(SemanticColorRole::Surface)
        .border(edge, 1.0)
        .radius(RadiusTier::Lg)
        .elevation(nana_ui::runtime::ElevationRole::Surface)
}
