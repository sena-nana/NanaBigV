//! 只在出问题时出现的一条提示，旁边就是解决办法。

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::{BilibiliStatus, EchoStatus, Ui};
use crate::voice::Microphone;
use crate::widgets::press;
use bigv_core::engine::Mode;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, button, callout, computed, dynamic, widget};
use nana_ui::runtime::{LengthSpec, Stack, StatusTone};
use nana_ui::theme::SpacingStep;

#[derive(Clone, PartialEq)]
struct Notice {
    text: String,
    label: &'static str,
    fix: Fix,
}

#[derive(Clone, Copy, PartialEq)]
enum Fix {
    Microphone,
    Model,
    Bilibili,
    EchoLive,
}

impl Fix {
    fn message(self) -> Msg {
        match self {
            Self::Microphone => Msg::ToggleVoiceInput,
            Self::Model => Msg::Open(Page::Manage(Place::Model)),
            Self::Bilibili => Msg::ConnectBilibili,
            Self::EchoLive => Msg::ConnectEchoLive,
        }
    }
}

/// 先说影响最大的。
fn current(ui: Ui) -> Option<Notice> {
    let session = ui.session.get()?;
    let notice = |text: String, label, fix| Some(Notice { text, label, fix });
    if let Microphone::Failed(error) = ui.voice.get().microphone {
        return notice(
            format!("听不到你说话：{error}"),
            "重新打开麦克风",
            Fix::Microphone,
        );
    }
    if let Some(error) = ui.audience_error.get() {
        return notice(
            format!("观众没有反应，因为模型请求失败，会自动重试：{error}"),
            "检查模型",
            Fix::Model,
        );
    }
    if session.mode == Mode::Live {
        match ui.bilibili.get() {
            BilibiliStatus::Failed(error) => {
                return notice(format!("收不到弹幕：{error}"), "重新连接", Fix::Bilibili);
            }
            BilibiliStatus::Reconnecting(error) => {
                return notice(
                    format!("弹幕断线，正在自动重连：{error}"),
                    "立即重连",
                    Fix::Bilibili,
                );
            }
            _ => {}
        }
    }
    if let Some(error) = ui.prompting.get().and_then(|state| state.error) {
        return notice(format!("提词没有更新：{error}"), "检查模型", Fix::Model);
    }
    match ui.echo.get() {
        EchoStatus::Failed(error) if ui.settings.with(|it| it.echo_live_auto_connect) => {
            notice(error, "重新连接", Fix::EchoLive)
        }
        _ => None,
    }
}

pub fn view(ui: Ui) -> impl IntoView {
    dynamic(computed(move || current(ui)), move |notice| {
        let Some(Notice { text, label, fix }) = notice.clone() else {
            return ().into_any();
        };
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .shrink(0.0)
                .padding_step(SpacingStep::Xl, SpacingStep::Md),
        )
        .children(
            callout(icons::ALERT_TRIANGLE, StatusTone::Warning, text).trailing(press(
                button(label).kind(ButtonKind::Text),
                ui,
                move || fix.message(),
            )),
        )
        .into_any()
    })
}
