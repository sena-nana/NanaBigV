//! 主播语音设置：识别模型和麦克风。

use crate::model::{Msg, Removal};
use crate::pages::settings::form;
use crate::ui::Ui;
use crate::voice::{Microphone, VoiceModel};
use crate::widgets::{action, note, press, row_of, setting, toggle};
use bigv_speech::DOWNLOAD_BYTES;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, GroupRow, IntoView, button, callout, progress, select, settings_group, signal,
};
use nana_ui::runtime::{LengthSpec, SelectChanged, SelectOption, StatusTone};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

pub fn view(ui: Ui) -> AnyView {
    form(
        "主播语音",
        "用麦克风听主播说话，在本机转成文字，声音不保存也不上传。",
        (
            settings_group(None, vec![model(ui)]).footer(problem(move || {
                match ui.voice.get().model {
                    VoiceModel::Failed(error) => error,
                    _ => String::new(),
                }
            })),
            settings_group(
                None,
                vec![
                    toggle(
                        "直播时听主播说话",
                        "暂停、结束和演练时不使用麦克风",
                        move || ui.settings.with(|settings| settings.voice_input),
                        move |on| ui.edit_settings(move |settings| settings.voice_input = on),
                    ),
                    microphone(ui),
                ],
            )
            .footer(problem(move || match ui.voice.get().microphone {
                Microphone::Failed(error) => error,
                _ => String::new(),
            })),
        ),
    )
}

fn problem(text: impl Fn() -> String + Send + 'static) -> impl IntoView {
    callout(icons::ALERT_TRIANGLE, StatusTone::Danger, text).quiet()
}

fn model(ui: Ui) -> GroupRow {
    let state = move || ui.voice.get().model;
    let received = move || match state() {
        VoiceModel::Downloading(bytes) => bytes,
        VoiceModel::Unpacking => DOWNLOAD_BYTES,
        _ => 0,
    };
    let busy = move || matches!(state(), VoiceModel::Downloading(_) | VoiceModel::Unpacking);
    let ready = move || state() == VoiceModel::Ready;
    setting(
        "识别模型",
        format!("SenseVoice，下载 {} MB，占用 230 MB", DOWNLOAD_BYTES >> 20),
        row_of(SpacingStep::Sm).width(None::<LengthSpec>).children((
            progress(DOWNLOAD_BYTES as f64)
                .value(move || received() as f64)
                .width(Some(LengthSpec::Px(96.0)))
                .visible(busy),
            note(move || match state() {
                VoiceModel::Downloading(bytes) => {
                    format!("{}%", bytes * 100 / DOWNLOAD_BYTES)
                }
                VoiceModel::Unpacking => "正在解包".into(),
                VoiceModel::Ready => "已安装".into(),
                _ => String::new(),
            })
            .visible(move || busy() || ready()),
            press(action("取消"), ui, || Msg::CancelVoiceDownload)
                .visible(move || matches!(state(), VoiceModel::Downloading(_))),
            press(action("删除"), ui, || {
                Msg::AskRemoval(Removal::VoiceModel)
            })
            .visible(ready),
            press(button("下载").kind(ButtonKind::Primary), ui, || {
                Msg::DownloadVoiceModel
            })
            .visible(move || !busy() && !ready()),
        )),
    )
}

fn microphone(ui: Ui) -> GroupRow {
    let saved = ui
        .settings
        .with_untracked(|settings| settings.microphone.clone());
    let chosen = signal(Some(Arc::<str>::from(saved.as_str())));
    let options = move || {
        let mut names = ui.voice.get().microphones;
        // 没插上的麦克风也要列出来，否则看不出选的是哪个。
        if !saved.is_empty() && !names.contains(&saved) {
            names.push(saved.clone());
        }
        let named = names
            .into_iter()
            .map(|name| SelectOption::new(name.clone(), name));
        std::iter::once(SelectOption::new("", "系统默认"))
            .chain(named)
            .collect::<Vec<_>>()
    };
    setting(
        "麦克风",
        "",
        select()
            .options(options)
            .model(chosen)
            .on(move |event: &SelectChanged| {
                let name = event.value.to_string();
                ui.edit_settings(move |settings| settings.microphone = name);
            })
            .width(Some(LengthSpec::Px(280.0))),
    )
}
