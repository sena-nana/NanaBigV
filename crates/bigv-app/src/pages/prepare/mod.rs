//! 准备：左边选方案或共用素材，右边是方案总览或素材编辑。

mod groups;
mod plan;
mod shared;
mod topics;

use crate::ui::Ui;
use crate::widgets::{page, rail_group, rail_row, row_of, styled, with_rail};
use bigv_core::clock::now_ms;
use bigv_core::config::{LiveAssistConfig, LivePlan, new_group, new_topic};
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, El, IntoView, Signal, computed, dynamic, icon_button, signal, widget,
};
use nana_ui::runtime::{LengthSpec, SemanticColorRole, Stack, Text};
use nana_ui::theme::{SpacingRole, SpacingStep, TextWeight, TypeRole};

/// 右侧正在看什么。`None` 表示还没指定，显示第一项。
#[derive(Debug, Clone, PartialEq)]
enum Place {
    Plan(Option<String>),
    Groups(Option<String>),
    Topics(Option<String>),
    Memes,
    Outline,
}

pub fn view(ui: Ui) -> impl IntoView {
    let place = signal(Place::Plan(None));
    let shown = computed(move || ui.config.with(|config| settle(place.get(), config)));
    with_rail(
        rail(ui, place, move || shown.get()),
        dynamic(shown, move |shown| match shown {
            Place::Plan(id) => page(plan::view(ui, place, id.as_deref())).into_any(),
            Place::Groups(id) => {
                page(shared::catalog(ui, place, shared::GROUPS, id.clone())).into_any()
            }
            Place::Topics(id) => {
                page(shared::catalog(ui, place, shared::TOPICS, id.clone())).into_any()
            }
            Place::Memes => page(shared::memes(ui)).into_any(),
            Place::Outline => page(shared::outline(ui)).into_any(),
        }),
    )
}

/// 把“没指定”或已被删除的对象换成实际存在的一项。
fn settle(place: Place, config: &LiveAssistConfig) -> Place {
    fn pick(id: Option<String>, mut ids: impl Iterator<Item = String> + Clone) -> Option<String> {
        id.filter(|id| ids.clone().any(|entry| &entry == id))
            .or_else(|| ids.next())
    }
    match place {
        Place::Plan(id) => {
            let id = id.filter(|id| config.plans.iter().any(|plan| &plan.id == id));
            Place::Plan(Some(id.unwrap_or_else(|| config.current_plan_id.clone())))
        }
        Place::Groups(id) => {
            let ids = config.audience_groups.iter().map(|group| group.id.clone());
            Place::Groups(pick(id, ids))
        }
        Place::Topics(id) => {
            let ids = config.topic_cards.iter().map(|topic| topic.id.clone());
            Place::Topics(pick(id, ids))
        }
        place => place,
    }
}

fn rail(
    ui: Ui,
    place: Signal<Place>,
    shown: impl Fn() -> Place + Send + Clone + 'static,
) -> impl IntoView {
    let plans = computed(move || {
        ui.config.with(|config| {
            let entry = |plan: &LivePlan| {
                let current = plan.id == config.current_plan_id;
                (plan.id.clone(), or_unnamed(&plan.title), current)
            };
            config.plans.iter().map(entry).collect::<Vec<_>>()
        })
    });
    let on = shown.clone();
    let shared = |label: &str, target: Place| {
        let (shown, open) = (shown.clone(), target.clone());
        rail_row(
            label.to_string(),
            String::new(),
            move || std::mem::discriminant(&shown()) == std::mem::discriminant(&target),
            move || place.set(open.clone()),
        )
    };
    (
        rail_group(
            "方案",
            icon_button(icons::PLUS, "新建方案")
                .compact(true)
                .on_activate(move || plan::duplicate(ui, place, None)),
            plans
                .each(
                    |entry| entry.clone(),
                    move |(id, title, current)| {
                        let (on, target) = (on.clone(), Place::Plan(Some(id)));
                        let open = target.clone();
                        rail_row(
                            title,
                            if current { "使用中" } else { "" }.to_string(),
                            move || on() == target,
                            move || place.set(open.clone()),
                        )
                    },
                )
                .gap(2.0),
        ),
        rail_group(
            "所有方案共用",
            (),
            nana_ui::runtime::view::column().gap(2.0).children((
                shared("观众组", Place::Groups(None)),
                shared("话题卡", Place::Topics(None)),
                shared("梗库", Place::Memes),
                shared("直播大纲", Place::Outline),
            )),
        ),
    )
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
fn add_group(ui: Ui, place: Signal<Place>, plan: String) {
    let id = format!("group-{}", now_ms());
    place.set(Place::Groups(Some(id.clone())));
    ui.edit_config(move |config| {
        config.audience_groups.push(new_group(id.clone()));
        edit_plan(config, &plan, |plan| plan.audience_group_ids.push(id));
    });
}

/// 新建话题卡并加入 `plan`，然后打开它。
fn add_topic(ui: Ui, place: Signal<Place>, plan: String, stage: bigv_core::config::TopicStage) {
    let id = format!("topic-{}", now_ms());
    place.set(Place::Topics(Some(id.clone())));
    ui.edit_config(move |config| {
        let mut topic = new_topic(id.clone());
        topic.stage = stage;
        config.topic_cards.push(topic);
        edit_plan(config, &plan, |plan| plan.topic_card_ids.push(id));
    });
}
