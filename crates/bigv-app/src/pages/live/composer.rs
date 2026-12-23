//! 输入卡片：主播刚说的话，以及冷场时的救急按钮。

use super::floating;
use crate::model::Msg;
use crate::ui::Ui;
use crate::voice::{Microphone, VoiceModel};
use crate::widgets::{note, press, row_of};
use bigv_core::planner::Rescue;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, WhenExt, button, spinner, widget};
use nana_ui::runtime::{
    Button, ControlSize, IconButton, LengthSpec, SemanticColorRole, SemanticPaint, Stack,
    TextInput, TextSubmitted,
};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    let submit = move |text: &str| {
        if !text.trim().is_empty() {
            ui.send(Msg::Voice(text.to_string()));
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
    widget(
        floating(SemanticColorRole::Border)
            .gap_step(SpacingStep::Xs)
            .padding(8.0),
    )
    .children((
        widget(input)
            .label(Some(Arc::from("主播语音文本")))
            .placeholder(move || {
                Arc::<str>::from(match ui.voice.get().microphone {
                    Microphone::Off | Microphone::Failed(_) => "主播刚说的话，回车提交",
                    Microphone::Opening => "正在打开麦克风…",
                    Microphone::Listening => "正在听主播说话，也可以打字后回车提交",
                    Microphone::Speaking => "主播正在说话…",
                })
            })
            .model(ui.voice_draft)
            .on_submit(move |event: &TextSubmitted| submit(&event.value.to_string()))
            .width(Some(LengthSpec::Fill)),
        row_of(SpacingStep::Xs).children((
            widget(Stack::row(0.0).shrink(0.0).padding_xy(8.0, 0.0)).children(note("冷场救急")),
            rescue(ui),
            widget(Stack::spacer()),
            ui.generating.then_show(|| {
                row_of(SpacingStep::Sm)
                    .width(None::<LengthSpec>)
                    .flex_shrink(Some(0.0))
                    .children((spinner(), note("正在生成")))
            }),
            microphone(ui),
            button("提交")
                .kind(ButtonKind::Primary)
                .bind(|button: &mut Button| button.icon = Some(icons::SEND))
                .disabled(move || ui.voice_draft.with(|draft| draft.trim().is_empty()))
                .on_activate(move || submit(&ui.voice_draft.get_untracked())),
        )),
    ))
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
                _ if on() => "停止听主播说话",
                _ if ui.voice.with(|voice| voice.model != VoiceModel::Ready) => {
                    "下载识别模型，自动听主播说话"
                }
                _ => "听主播说话",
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

fn rescue(ui: Ui) -> impl IntoView {
    let disabled =
        move || ui.session.get().is_none_or(|session| session.paused) || ui.generating.get();
    Rescue::ALL
        .into_iter()
        .map(|rescue| {
            let icon = match rescue {
                Rescue::Question => icons::HELP_CIRCLE,
                Rescue::Praise => icons::HEART,
                Rescue::Passerby => icons::USER,
                Rescue::Roast => icons::MOOD_WINK,
            };
            press(
                widget(
                    Button::new(rescue.label())
                        .icon(icon)
                        .kind(ButtonKind::Menu)
                        .size(ControlSize::Small),
                )
                .disabled(disabled),
                ui,
                move || Msg::Rescue(rescue),
            )
        })
        .collect::<Vec<_>>()
}
