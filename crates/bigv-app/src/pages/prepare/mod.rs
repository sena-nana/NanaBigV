//! 直播内容：方案总览，以及所有方案共用的素材。

mod groups;
mod plan;
mod shared;
mod topics;

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::widgets::{row_of, styled};
use bigv_core::clock::now_ms;
use bigv_core::config::{LiveAssistConfig, LivePlan, TopicStage, new_group, new_topic};
use nana_ui::runtime::view::{El, IntoView, widget};
use nana_ui::runtime::{LengthSpec, SemanticColorRole, Stack, Text};
use nana_ui::theme::{SpacingRole, SpacingStep, TextWeight, TypeRole};

pub use plan::view as plan;
pub use shared::{groups, script, topics};

fn open(ui: Ui, place: Place) {
    ui.send(Msg::Open(Page::Manage(place)));
}

// ---- 各页共用 ----

fn or_unnamed(title: &str) -> String {
    if title.trim().is_empty() {
        "未命名".into()
    } else {
        title.to_string()
    }
}

fn form() -> El<Stack> {
    widget(
        Stack::column(0.0)
            .gap_step(SpacingRole::GroupInPage)
            .width(LengthSpec::Fill)
            .max_width(760.0),
    )
}

fn title_row(name: impl Fn() -> String + Send + 'static, tools: impl IntoView) -> impl IntoView {
    row_of(SpacingStep::Sm).children((
        styled(
            name,
            TypeRole::Heading,
            TextWeight::Bold,
            SemanticColorRole::Text,
        )
        .bind(|text: &mut Text| *text = text.clone().truncating()),
        widget(Stack::spacer()),
        tools,
    ))
}

fn edit_plan(config: &mut LiveAssistConfig, id: &str, edit: impl FnOnce(&mut LivePlan)) {
    if let Some(plan) = config.plans.iter_mut().find(|plan| plan.id == id) {
        edit(plan);
    }
}

/// 新建观众组并加入 `plan`，然后打开它。
fn add_group(ui: Ui, plan: String) {
    let id = format!("group-{}", now_ms());
    let place = Place::Groups(Some(id.clone()));
    ui.edit_config(move |config| {
        config.audience_groups.push(new_group(id.clone()));
        edit_plan(config, &plan, |plan| plan.audience_group_ids.push(id));
    });
    open(ui, place);
}

/// 新建话题卡并加入 `plan`，然后打开它。
fn add_topic(ui: Ui, plan: String, stage: TopicStage) {
    let id = format!("topic-{}", now_ms());
    let place = Place::Topics(Some(id.clone()));
    ui.edit_config(move |config| {
        let mut topic = new_topic(id.clone());
        topic.stage = stage;
        config.topic_cards.push(topic);
        edit_plan(config, &plan, |plan| plan.topic_card_ids.push(id));
    });
    open(ui, place);
}
