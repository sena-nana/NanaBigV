//! 首次使用引导：练习前要准备的两件事，做完或不想看了就消失。

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::voice::VoiceModel;
use crate::widgets::{action, body, grow_col, note, plate, press, row_of, section};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, button, widget};
use nana_ui::runtime::{IconGlyph, SemanticColorRole, Stack};
use nana_ui::theme::SpacingStep;

/// 引导是否还需要显示。
pub fn needed(ui: Ui) -> bool {
    let dismissed = ui.settings.with(|settings| settings.guide_dismissed);
    !dismissed && !(ui.model_ready.get() && hears(ui))
}

fn hears(ui: Ui) -> bool {
    ui.voice.with(|voice| voice.model == VoiceModel::Ready)
}

pub fn view(ui: Ui) -> impl IntoView {
    crate::widgets::col(SpacingStep::Md).children((
        row_of(SpacingStep::Sm).children((
            section("第一次用，先准备两样"),
            widget(Stack::spacer()),
            press(button("不再显示").kind(ButtonKind::Text), ui, || {
                Msg::EditSettings(Box::new(|settings| settings.guide_dismissed = true))
            }),
        )),
        step(
            ui,
            "接上模型",
            "观众、分析和提词都靠它。填一个 OpenAI 兼容接口的地址、密钥和模型名。",
            "去填写",
            Place::Model,
            move || ui.model_ready.get(),
        ),
        step(
            ui,
            "装上语音识别",
            "下载约 156 MB 的识别模型，在本机把你说的话转成文字。不装也能打字练。",
            "去下载",
            Place::Voice,
            move || hears(ui),
        ),
    ))
}

fn step(
    ui: Ui,
    title: &'static str,
    detail: &'static str,
    label: &'static str,
    place: Place,
    done: impl Fn() -> bool + Copy + Send + 'static,
) -> impl IntoView {
    plate().children(
        row_of(SpacingStep::Md).children((
            widget(IconGlyph::new(icons::CIRCLE).size(20.0)).bind(move |glyph: &mut IconGlyph| {
                let done = done();
                glyph.icon = if done {
                    icons::CIRCLE_CHECK
                } else {
                    icons::CIRCLE
                };
                glyph.style.set_foreground(Some(if done {
                    SemanticColorRole::Success
                } else {
                    SemanticColorRole::Muted
                }));
            }),
            grow_col(SpacingStep::Xxs).children((body(title.to_string()), note(detail))),
            press(action(label), ui, move || {
                Msg::Open(Page::Manage(place.clone()))
            })
            .visible(move || !done()),
        )),
    )
}
