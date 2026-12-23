//! 方案总览：这场播什么、谁来看、聊什么、不能提什么，一页看全。

use super::{add_group, add_topic, edit_plan, open, or_unnamed};
use crate::model::{Msg, Removal};
use crate::navigation::Place;
use crate::ui::Ui;
use crate::widgets::{
    action, block, col, grid, labeled, line_input, note, page, paragraph, plate, press, row_of,
    section, styled, words, wrapping,
};
use bigv_core::clock::now_ms;
use bigv_core::config::{LiveAssistConfig, LivePlan, StreamOutline, TopicStage};
use bigv_core::engine::{Mode, PracticeBlocker};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, ChipElExt, EachExt, IntoView, button, chip, computed, icon_button, widget,
};
use nana_ui::runtime::{
    AlignSpec, IconGlyph, InteractiveCard, LengthSpec, SemanticColorRole, Stack,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

/// 以一份方案为底新建，省得重新勾选；没指定时用当前方案。
fn duplicate(ui: Ui, from: Option<String>) {
    let id = format!("plan-{}", now_ms());
    let place = Place::Plan(Some(id.clone()));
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
    open(ui, place);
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

pub fn view(ui: Ui, id: Option<&str>) -> AnyView {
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
        .map(|stage| stage_column(ui, id.clone(), stage))
        .collect();
    let group_plan = id.clone();
    let (title, summary, tools) = heading(ui, id.clone());
    let content = (
        picker(ui, id.clone()),
        plate().children(grid(150.0).children((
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
                "你今天的状态（观众会照顾到）",
                line_input(plan.host_state, "例如：嗓子不舒服，少笑", set!(host_state)).width(fill),
            ),
        ))),
        col(SpacingStep::Md).children((
            row_of(SpacingStep::Sm).children((
                section("谁来看"),
                note("点卡片选择是否参与"),
                widget(Stack::spacer()),
                icon_button(icons::PLUS, "新建观众组")
                    .compact(true)
                    .on_activate(move || add_group(ui, group_plan.clone())),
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
                        move || open(ui, edit.clone()),
                    )
                }
            })
            .container(grid(180.0)),
        )),
        col(SpacingStep::Md).children((
            row_of(SpacingStep::Sm).children((
                section("聊什么"),
                note("提词板从这里挑备用话题；观众看不到"),
            )),
            grid(150.0)
                .bind(|grid| *grid = grid.clone().align(AlignSpec::Start))
                .children(stages),
        )),
        outline(ui, id.clone(), plan.outline),
        grid(240.0).children((
            plate().children(block(
                "希望聊到",
                words(&plan.focus_topics, "添加话题，回车确认", set!(focus_topics)),
            )),
            plate().children(block(
                "不要提到（命中即拦截）",
                words(
                    &plan.banned_topics,
                    "添加禁用词，回车确认",
                    set!(banned_topics),
                ),
            )),
        )),
    );
    page(title, summary, tools, content).into_any()
}

/// 所有方案排成一行，点一下换着看。
fn picker(ui: Ui, shown: String) -> impl IntoView {
    let plans = computed(move || {
        ui.config.with(|config| {
            let entry = |plan: &LivePlan| {
                let current = plan.id == config.current_plan_id;
                (plan.id.clone(), or_unnamed(&plan.title), current)
            };
            config.plans.iter().map(entry).collect::<Vec<_>>()
        })
    });
    row_of(SpacingStep::Xs).children((
        plans
            .each(Clone::clone, move |(id, title, current)| {
                let on = id == shown;
                let label = if current {
                    format!("{title} · 使用中")
                } else {
                    title
                };
                chip(Arc::<str>::from(label))
                    .bind(move |chip| chip.selected = on)
                    .on_activate(move || open(ui, Place::Plan(Some(id.clone()))))
            })
            .container(
                wrapping(SpacingStep::Xs)
                    .width(None::<LengthSpec>)
                    .flex_shrink(Some(1.0)),
            ),
        icon_button(icons::PLUS, "新建方案")
            .compact(true)
            .on_activate(move || duplicate(ui, None)),
    ))
}

/// 标题、一行概况和右侧操作。
fn heading(
    ui: Ui,
    id: String,
) -> (
    impl Fn() -> String + Send + 'static,
    impl Fn() -> String + Send + 'static,
    impl IntoView,
) {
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
            "{} 个观众组 · {} 个话题 · {} 个禁用词",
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
    let (practise, start, switch, copy, remove) =
        (id.clone(), id.clone(), id.clone(), id.clone(), id);
    (
        title,
        summary,
        row_of(SpacingStep::Sm).width(None::<LengthSpec>).children((
            press(action("删除"), ui, move || {
                Msg::AskRemoval(Removal::Plan(remove.clone()))
            })
            .visible(move || ui.config.with(|config| config.plans.len() > 1)),
            action("复制").on_activate(move || duplicate(ui, Some(copy.clone()))),
            button("换成这个方案")
                .kind(ButtonKind::Primary)
                .on_activate(move || {
                    let id = switch.clone();
                    ui.edit_config(move |config| config.current_plan_id = id);
                })
                .visible(can_switch),
            press(action("用它开播"), ui, move || {
                Msg::StartWithPlan(Mode::Live, start.clone())
            })
            .visible(idle),
            press(
                button("用它练习").kind(ButtonKind::Primary),
                ui,
                move || Msg::StartWithPlan(Mode::Practice, practise.clone()),
            )
            .visible(move || {
                let blocked = ui.practice_blocker.get() == Some(PracticeBlocker::NoModel);
                idle() && !blocked
            }),
        )),
    )
}

/// 这份方案的大纲：提词板参考它，观众看不到。
fn outline(ui: Ui, id: String, outline: StreamOutline) -> impl IntoView {
    macro_rules! set {
        ($field:ident) => {{
            let id = id.clone();
            move |value| {
                let id = id.clone();
                ui.edit_config(move |config| {
                    edit_plan(config, &id, |plan| plan.outline.$field = value);
                });
            }
        }};
    }
    col(SpacingStep::Md).children((
        row_of(SpacingStep::Sm).children((section("大纲"), note("提词板会参考；可以不写"))),
        plate().children(grid(240.0).children((
            labeled(
                "开场",
                paragraph(outline.opening, "先说什么", set!(opening)),
            ),
            labeled(
                "主要内容",
                paragraph(outline.main_content, "中间讲什么", set!(main_content)),
            ),
            labeled(
                "收尾",
                paragraph(outline.closing, "怎么结束", set!(closing)),
            ),
            labeled(
                "互动点",
                words(
                    &outline.interaction_points,
                    "例如：投票选地图，回车添加",
                    set!(interaction_points),
                ),
            ),
            labeled(
                "禁止跑偏（命中即拦截）",
                words(
                    &outline.forbidden_detours,
                    "添加词语，回车确认",
                    set!(forbidden_detours),
                ),
            ),
        ))),
    ))
}

fn stage_column(ui: Ui, plan: String, stage: TopicStage) -> impl IntoView + use<> {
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
            icon_button(icons::PLUS, "新建话题")
                .compact(true)
                .on_activate(move || add_topic(ui, plan.clone(), stage)),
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
                    move || open(ui, edit.clone()),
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
            col(SpacingStep::Xs).children((
                row_of(SpacingStep::Sm).children((
                    widget(IconGlyph::new(icons::CIRCLE).size(16.0)).bind(
                        move |glyph: &mut IconGlyph| {
                            let (icon, color) = if chosen.get() {
                                (icons::CIRCLE_CHECK, SemanticColorRole::Accent)
                            } else {
                                (icons::CIRCLE, SemanticColorRole::Faint)
                            };
                            glyph.icon = icon;
                            glyph.style.set_foreground(Some(color));
                        },
                    ),
                    styled(
                        pick.title,
                        TypeRole::Body,
                        TextWeight::Semibold,
                        SemanticColorRole::Text,
                    )
                    .flex_grow(Some(1.0))
                    .flex_shrink(Some(1.0))
                    .min_width(Some(LengthSpec::Px(0.0))),
                    icon_button(icons::PENCIL, "编辑")
                        .compact(true)
                        .on_activate(edit),
                )),
                note(pick.detail),
            )),
        )
}
