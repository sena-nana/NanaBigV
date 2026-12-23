//! 直播台：一列从上到下是状态栏、提词、时间线、当前候选和输入。

mod composer;
mod review;
mod status_bar;
mod timeline;

use crate::ui::Ui;
use crate::voice::Microphone;
use bigv_core::config::LiveAssistConfig;
use bigv_core::planner::InteractionKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, callout, divider, status_badge, widget};
use nana_ui::runtime::{AlignSpec, LengthSpec, SemanticColorRole, Stack, StatusTone};
use nana_ui::theme::{RadiusTier, SpacingStep};
use std::sync::Arc;

pub use status_bar::session_state;

/// 窗口再宽，一列也只到这里：时间线两侧隔太远就读不成对话。
const COLUMN: f32 = 860.0;

pub fn view(ui: Ui) -> impl IntoView {
    widget(Stack::fill_column(0.0).min_height(LengthSpec::Px(0.0))).children((
        status_bar::view(ui),
        divider(),
        timeline::prompter(ui),
        notices(ui),
        timeline::view(ui),
        centered(
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .gap_step(SpacingStep::Md)
                    .padding_step(SpacingStep::Xl, SpacingStep::Xl),
            )
            .children((review::view(ui), composer::view(ui))),
        ),
    ))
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

/// 浮在时间线下方的卡片。
fn floating(edge: SemanticColorRole) -> Stack {
    Stack::column(0.0)
        .width(LengthSpec::Fill)
        .shrink(0.0)
        .surface(SemanticColorRole::Surface)
        .border(edge, 1.0)
        .radius(RadiusTier::Lg)
        .elevation(nana_ui::runtime::ElevationRole::Surface)
}

/// 只提示会让生成变差或停下的情况。
fn notices(ui: Ui) -> impl IntoView {
    let message = move || {
        let no_audience = |config: &LiveAssistConfig| config.active_groups().next().is_none();
        if ui.config.with(no_audience) {
            "当前方案没有选观众组，不会生成互动。请在方案里勾选。".to_string()
        } else if let Microphone::Failed(error) = ui.voice.get().microphone {
            format!("听不到主播说话：{error}。点麦克风按钮重试，或先手动输入。")
        } else if let Some(error) = ui.model_error.get() {
            format!("模型请求失败，已改用本地模板：{error}")
        } else if ui.rate_limited.get() {
            "已达到每分钟生成上限，稍后自动恢复；冷场救急不受限。".to_string()
        } else {
            String::new()
        }
    };
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .padding_step(SpacingStep::Xl, SpacingStep::Md),
    )
    .visible(move || !message().is_empty())
    .children(callout(icons::ALERT_TRIANGLE, StatusTone::Warning, message))
}

/// 礼物、SC、舰长的标签；普通弹幕没有。
fn paid_badge(kind: InteractionKind, amount: Option<&str>) -> Option<impl IntoView + use<>> {
    (kind != InteractionKind::Danmaku).then(|| {
        let label = match amount {
            Some(amount) => format!("{} {amount}", kind.label()),
            None => kind.label().to_string(),
        };
        status_badge(Arc::<str>::from(label)).tone(StatusTone::Warning)
    })
}
