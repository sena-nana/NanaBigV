//! 麦克风和手动输入：主播说的话从这里进来。

use super::floating;
use crate::model::Msg;
use crate::ui::Ui;
use crate::voice::{Microphone, VoiceModel};
use crate::widgets::row_of;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, icon_button, widget};
use nana_ui::runtime::{
    ControlSize, IconButton, LengthSpec, SemanticColorRole, SemanticPaint, TextInput, TextSubmitted,
};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    let submit = move |text: &str| {
        if !text.trim().is_empty() {
            ui.send(Msg::Say(text.to_string()));
            ui.voice_draft.set(String::new());
        }
    };
    // 边框由卡片画，输入框自己不再画一层。
    let mut input = TextInput::new("").size(ControlSize::Large);
    input.style.set_background(None);
    input.style.set_border(None);
    let flat = SemanticPaint {
        background: Some(SemanticColorRole::Surface),
        border: Some(SemanticColorRole::Surface),
        ..SemanticPaint::default()
    };
    input.style.interaction.hovered = flat;
    input.style.interaction.focused = flat;
    input.style_override = true;
    let paused = move || ui.session.get().is_none_or(|session| session.paused);
    widget(floating(SemanticColorRole::Border).padding(6.0)).children(
        row_of(SpacingStep::Xs).children((
            microphone(ui),
            widget(input)
                .label(Some(Arc::from("你说的话")))
                .placeholder(move || {
                    Arc::<str>::from(match ui.voice.get().microphone {
                        _ if paused() => "已暂停",
                        Microphone::Off | Microphone::Failed(_) => "输入你说的话，回车发出",
                        Microphone::Opening => "正在打开麦克风…",
                        Microphone::Listening => "正在听你说话，也可以打字",
                        Microphone::Speaking => "听到你在说话…",
                    })
                })
                .disabled(paused)
                .model(ui.voice_draft)
                .on_submit(move |event: &TextSubmitted| submit(&event.value.to_string()))
                .flex_grow(Some(1.0))
                .flex_shrink(Some(1.0))
                .width(None::<LengthSpec>),
            icon_button(icons::SEND, "发出")
                .on_activate(move || submit(&ui.voice_draft.get_untracked()))
                .disabled(move || ui.voice_draft.with(|draft| draft.trim().is_empty())),
        )),
    )
}

fn microphone(ui: Ui) -> impl IntoView {
    let state = move || ui.voice.get().microphone;
    let on = move || {
        ui.voice.with(|voice| voice.model == VoiceModel::Ready)
            && ui.settings.with(|settings| settings.voice_input)
    };
    widget(IconButton::new(icons::MICROPHONE, ""))
        .label(move || {
            Arc::<str>::from(match state() {
                Microphone::Failed(_) => "重新打开麦克风",
                _ if on() => "关闭麦克风",
                _ if ui.voice.with(|voice| voice.model != VoiceModel::Ready) => "安装语音识别",
                _ => "打开麦克风",
            })
        })
        .bind(move |button: &mut IconButton| {
            button.icon = if on() {
                icons::MICROPHONE
            } else {
                icons::MICROPHONE_OFF
            };
            button.kind = match state() {
                Microphone::Off | Microphone::Opening => ButtonKind::Ghost,
                Microphone::Listening => ButtonKind::Subtle,
                Microphone::Speaking => ButtonKind::Primary,
                Microphone::Failed(_) => ButtonKind::Danger,
            };
        })
        .on_activate(move || ui.send(Msg::ToggleVoiceInput))
}
