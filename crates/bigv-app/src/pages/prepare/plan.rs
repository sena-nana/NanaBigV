//! 方案总览：这场播什么、谁来看、聊什么、不能提什么，一页看全。

use super::{Place, add_group, add_topic, edit_plan, or_unnamed};
use crate::model::{Msg, Removal};
use crate::ui::Ui;
use crate::widgets::{
    action, block, col, columns, grid, grow_col, labeled, line_input, note, page_heading, press,
    row_of, section, styled, words,
};
use bigv_core::clock::now_ms;
use bigv_core::config::{LiveAssistConfig, LivePlan, TopicStage};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, EachExt, IntoView, Signal, button, computed, icon_button, status_badge, widget,
};
use nana_ui::runtime::{
    AlignSpec, InteractiveCard, LengthSpec, SemanticColorRole, Stack, StatusTone, Text,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};

/// 以一份方案为底新建，省得重新勾选；没指定时用当前方案。
pub fn duplicate(ui: Ui, place: Signal<Place>, from: Option<String>) {
    let id = format!("plan-{}", now_ms());
    place.set(Place::Plan(Some(id.clone())));
    ui.edit_config(move |config| {
        let source = config
            .plans
            .iter()
            .find(|plan| Some(&plan.id) == from.as_ref())
            .unwrap_or(config.current_plan());
        let plan = LivePlan {
            id,
            title: match from {
                Some(_) => format!("{} 副本", source.title),
                None => "新方案".into(),
            },
            ..source.clone()
        };
        config.plans.push(plan);
    });
}

/// 可以勾选进方案的一项素材。
#[derive(Clone, PartialEq, Eq, Hash)]
struct Pick {
    id: String,
    title: String,
    detail: String,
}

type Members = fn(&LivePlan) -> &Vec<String>;
type MembersMut = fn(&mut LivePlan) -> &mut Vec<String>;

pub fn view(ui: Ui, place: Signal<Place>, id: Option<&str>) -> AnyView {
    let config = ui.config.get_untracked();
    let Some(plan) = config
        .plans
        .iter()
        .find(|plan| Some(plan.id.as_str()) == id)
        .cloned()
    else {
        return ().into_any();
    };
    let id = plan.id.clone();
    macro_rules! set {
        ($field:ident) => {{
            let id = id.clone();
            move |value| {
                let id = id.clone();
                ui.edit_config(move |config| edit_plan(config, &id, |plan| plan.$field = value));
            }
        }};
    }
    let fill = Some(LengthSpec::Fill);
    let stages: Vec<_> = TopicStage::ALL
        .into_iter()
        .map(|stage| stage_column(ui, place, id.clone(), stage))
        .collect();
    let group_plan = id.clone();
    (
        heading(ui, place, id.clone()),
        columns(4).children((
            labeled(
                "方案名称",
                line_input(plan.title, "例如：周五杂谈", set!(title)).width(fill),
            ),
            labeled(
                "直播类型",
                line_input(plan.stream_type, "杂谈、游戏、绘画…", set!(stream_type)).width(fill),
            ),
            labeled(
                "今天的主题",
                line_input(plan.theme, "例如：解谜游戏通关", set!(theme)).width(fill),
            ),
            labeled(
                "主播状态（弹幕会照顾到）",
                line_input(plan.host_state, "例如：嗓子不舒服，少笑", set!(host_state)).width(fill),
            ),
        )),
        col(SpacingStep::Md).children((
            row_of(SpacingStep::Sm).children((
                section("谁来看"),
                note("点卡片选择是否参与"),
                widget(Stack::spacer()),
                action("新建观众组").on_activate(move || add_group(ui, place, group_plan.clone())),
            )),
            computed(move || {
                ui.config.with(|config| {
                    let groups = config.audience_groups.iter();
                    groups
                        .map(|group| Pick {
                            id: group.id.clone(),
                            title: or_unnamed(&group.name),
                            detail: group.use_case.clone(),
                        })
                        .collect::<Vec<_>>()
                })
            })
            .each(Pick::clone, {
                let id = id.clone();
                move |pick| {
                    let edit = Place::Groups(Some(pick.id.clone()));
                    pick_card(
                        ui,
                        id.clone(),
                        pick,
                        |plan| &plan.audience_group_ids,
                        |plan| &mut plan.audience_group_ids,
                        move || place.set(edit.clone()),
                    )
                }
            })
            .container(grid(200.0)),
        )),
        col(SpacingStep::Md).children((
            row_of(SpacingStep::Sm).children((section("聊什么"), note("按直播阶段给主播提词"))),
            grid(170.0)
                .bind(|grid| *grid = grid.clone().align(AlignSpec::Start))
                .children(stages),
        )),
        grid(320.0).children((
            block(
                "希望聊到",
                words(&plan.focus_topics, "添加话题，回车确认", set!(focus_topics)),
            ),
            block(
                "不要提到（命中即拦截）",
                words(
                    &plan.banned_topics,
                    "添加禁用词，回车确认",
                    set!(banned_topics),
                ),
            ),
        )),
    )
        .into_any()
}

fn heading(ui: Ui, place: Signal<Place>, id: String) -> impl IntoView {
    let find = {
        let id = id.clone();
        move |config: &LiveAssistConfig| config.plans.iter().find(|plan| plan.id == id).cloned()
    };
    let title = {
        let find = find.clone();
        move || {
            let plan = ui.config.with(&find);
            plan.map(|plan| or_unnamed(&plan.title)).unwrap_or_default()
        }
    };
    let summary = move || {
        let Some(plan) = ui.config.with(&find) else {
            return String::new();
        };
        let counts = format!(
            "{} 个观众组 · {} 张话题卡 · {} 个禁用词",
            plan.audience_group_ids.len(),
            plan.topic_card_ids.len(),
            plan.banned_topics.len()
        );
        if plan.stream_type.trim().is_empty() {
            counts
        } else {
            format!("{} · {counts}", plan.stream_type)
        }
    };
    let is_current = {
        let id = id.clone();
        move || ui.config.with(|config| config.current_plan_id == id)
    };
    let idle = move || ui.session.get().is_none();
    let can_switch = {
        let is_current = is_current.clone();
        move || !idle() && !is_current()
    };
    let (start, switch, copy, remove) = (id.clone(), id.clone(), id.clone(), id);
    page_heading(
        title,
        summary,
        row_of(SpacingStep::Sm).width(None::<LengthSpec>).children((
            status_badge("使用中")
                .tone(StatusTone::Success)
                .visible(move || !idle() && is_current()),
            press(action("删除"), ui, move || {
                Msg::AskRemoval(Removal::Plan(remove.clone()))
            })
            .visible(move || ui.config.with(|config| config.plans.len() > 1)),
            action("复制").on_activate(move || duplicate(ui, place, Some(copy.clone()))),
            button("换成这个方案")
                .kind(ButtonKind::Primary)
                .on_activate(move || {
                    let id = switch.clone();
                    ui.edit_config(move |config| config.current_plan_id = id);
                })
                .visible(can_switch),
            press(
                button("用这个方案开播").kind(ButtonKind::Primary),
                ui,
                move || Msg::StartWithPlan(start.clone()),
            )
            .visible(idle),
        )),
    )
}

fn stage_column(
    ui: Ui,
    place: Signal<Place>,
    plan: String,
    stage: TopicStage,
) -> impl IntoView + use<> {
    let topics = computed(move || {
        ui.config.with(|config| {
            let topics = config.topic_cards.iter();
            topics
                .filter(|topic| topic.stage == stage)
                .map(|topic| Pick {
                    id: topic.id.clone(),
                    title: or_unnamed(&topic.title),
                    detail: topic.host_talking_point.clone(),
                })
                .collect::<Vec<_>>()
        })
    });
    let owner = plan.clone();
    col(SpacingStep::Md).children((
        row_of(SpacingStep::Xs).children((
            note(stage.label().to_string()),
            widget(Stack::spacer()),
            icon_button(icons::PLUS, "新建话题卡")
                .compact(true)
                .on_activate(move || add_topic(ui, place, plan.clone(), stage)),
        )),
        topics
            .each(Pick::clone, move |pick| {
                let edit = Place::Topics(Some(pick.id.clone()));
                pick_card(
                    ui,
                    owner.clone(),
                    pick,
                    |plan| &plan.topic_card_ids,
                    |plan| &mut plan.topic_card_ids,
                    move || place.set(edit.clone()),
                )
            })
            .gap(8.0),
    ))
}

/// 点卡片切换是否加入方案，点铅笔去编辑。
fn pick_card(
    ui: Ui,
    plan_id: String,
    pick: Pick,
    members: Members,
    members_mut: MembersMut,
    edit: impl Fn() + Send + Sync + 'static,
) -> impl IntoView {
    let chosen = {
        let (plan_id, id) = (plan_id.clone(), pick.id.clone());
        computed(move || {
            ui.config.with(|config| {
                let plan = config.plans.iter().find(|plan| plan.id == plan_id);
                plan.is_some_and(|plan| members(plan).contains(&id))
            })
        })
    };
    let id = pick.id;
    widget(InteractiveCard::new())
        .bind(move |card| card.selected = chosen.get())
        .on_activate(move || {
            let (plan_id, id) = (plan_id.clone(), id.clone());
            ui.edit_config(move |config| {
                edit_plan(config, &plan_id, |plan| {
                    let members = members_mut(plan);
                    match members.iter().position(|entry| entry == &id) {
                        Some(index) => drop(members.remove(index)),
                        None => members.push(id),
                    }
                });
            });
        })
        .children(
            widget(
                Stack::row(0.0)
                    .width(LengthSpec::Fill)
                    .grow(1.0)
                    .gap_step(SpacingStep::Sm)
                    .align(AlignSpec::Start),
            )
            .children((
                grow_col(SpacingStep::Xxs).children((
                    styled(
                        pick.title,
                        TypeRole::Body,
                        TextWeight::Semibold,
                        SemanticColorRole::Text,
                    ),
                    note(pick.detail),
                    styled(
                        move || if chosen.get() { "已选" } else { "未选" }.to_string(),
                        TypeRole::Meta,
                        TextWeight::Medium,
                        SemanticColorRole::Muted,
                    )
                    .bind(move |text: &mut Text| {
                        let color = if chosen.get() {
                            SemanticColorRole::Accent
                        } else {
                            SemanticColorRole::Muted
                        };
                        *text = text.clone().color(color);
                    }),
                )),
                icon_button(icons::PENCIL, "编辑")
                    .compact(true)
                    .on_activate(edit),
            )),
        )
}
