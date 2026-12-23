//! 直播：左边是按话轮排开的时间线，右边是固定不动的审核台。

mod desk;
mod timeline;

use crate::ui::Ui;
use crate::widgets::avatar;
use bigv_core::config::LiveAssistConfig;
use bigv_core::planner::InteractionKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{IntoView, callout, status_badge, widget};
use nana_ui::runtime::{Divider, LengthSpec, SemanticColorRole, Stack, StatusTone};
use nana_ui::theme::SpacingStep;
use std::sync::Arc;

const DESK_WIDTH: f32 = 384.0;

pub fn view(ui: Ui) -> impl IntoView {
    widget(Stack::fill_row(0.0).min_height(LengthSpec::Px(0.0))).children((
        widget(
            Stack::column(0.0)
                .height(LengthSpec::Fill)
                .grow(1.0)
                .shrink(1.0)
                .min_width(LengthSpec::Px(0.0))
                .min_height(LengthSpec::Px(0.0)),
        )
        .children((notices(ui), timeline::view(ui))),
        widget(Divider::vertical()),
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Px(DESK_WIDTH))
                .height(LengthSpec::Fill)
                .min_height(LengthSpec::Px(0.0))
                .shrink(0.0)
                .surface(SemanticColorRole::Surface),
        )
        .children(desk::view(ui)),
    ))
}

/// 只提示会让生成变差或停下的情况。
fn notices(ui: Ui) -> impl IntoView {
    let message = move || {
        let no_audience = |config: &LiveAssistConfig| config.active_groups().next().is_none();
        if ui.config.with(no_audience) {
            "当前方案没有选观众组，不会生成互动。请到“准备”里勾选。".to_string()
        } else if let Some(error) = ui.model_error.get() {
            format!("模型请求失败，已改用本地模板：{error}")
        } else if ui.rate_limited.get() {
            "已达到每分钟生成上限，稍后自动恢复；救场按钮不受限。".to_string()
        } else {
            String::new()
        }
    };
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .padding_step(SpacingStep::Xxxl, SpacingStep::Md),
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
        status_badge(Arc::<str>::from(label)).tone(StatusTone::Info)
    })
}
