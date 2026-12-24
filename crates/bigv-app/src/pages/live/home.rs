//! 还没开始时：选方案，然后练习或直播。

use super::{centered, guide};
use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::update::UpdateStatus;
use crate::voice::VoiceModel;
use crate::widgets::{
    action, body, col, grid, note, plate, press, row_of, scroll, section, styled, wrapping,
};
use bigv_core::engine::{Mode, PracticeBlocker, practice_label};
use nana_ui::ButtonKind;
use nana_ui::core::Icon;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    ChipElExt, EachExt, IntoView, WhenExt, button, callout, chip, computed, dynamic, widget,
};
use nana_ui::runtime::{IconGlyph, LengthSpec, SemanticColorRole, Stack, StatusTone};
use nana_ui::theme::{SpacingRole, SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    scroll(centered(
        widget(
            Stack::column(0.0)
                .width(LengthSpec::Fill)
                .gap_step(SpacingRole::GroupInPage)
                .padding_step(SpacingStep::Xxxl, SpacingStep::Xxxl),
        )
        .children((
            update(ui),
            (move || guide::needed(ui)).then_show(move || guide::view(ui)),
            plans(ui),
            grid(280.0).children((practice(ui), live(ui))),
            voice(ui),
            latest(ui),
        )),
    ))
}

/// 有新版本时提醒一句，细节在设置里。
fn update(ui: Ui) -> impl IntoView {
    dynamic(ui.update, move |update| {
        let text = match update {
            UpdateStatus::Available(release) => format!("有新版本 {}。", release.version),
            UpdateStatus::Ready(_) => "新版本已经下载好。".to_string(),
            _ => return ().into_any(),
        };
        callout(icons::DOWNLOAD, StatusTone::Info, text)
            .trailing(press(
                button("去更新").kind(ButtonKind::Text),
                ui,
                || Msg::Open(Page::Manage(Place::General)),
            ))
            .into_any()
    })
}

fn plans(ui: Ui) -> impl IntoView {
    let plans = computed(move || {
        ui.config.with(|config| {
            let entry = |plan: &bigv_core::config::LivePlan| (plan.id.clone(), plan.title.clone());
            config.plans.iter().map(entry).collect::<Vec<_>>()
        })
    });
    col(SpacingStep::Md).children((
        styled(
            "今天播什么".to_string(),
            TypeRole::Title,
            TextWeight::Bold,
            SemanticColorRole::Text,
        ),
        row_of(SpacingStep::Sm).children((
            plans
                .each(Clone::clone, move |(id, title)| {
                    let (current, target) = (id.clone(), id);
                    chip(Arc::<str>::from(title))
                        .bind(move |chip| {
                            chip.selected =
                                ui.config.with(|config| config.current_plan_id == current);
                        })
                        .on_activate(move || {
                            let id = target.clone();
                            ui.edit_config(move |config| config.current_plan_id = id);
                        })
                })
                .container(
                    wrapping(SpacingStep::Xs)
                        .width(None::<LengthSpec>)
                        .flex_shrink(Some(1.0)),
                ),
            press(action("编辑方案"), ui, || {
                Msg::Open(Page::Manage(Place::Plan(None)))
            }),
        )),
        note(move || {
            ui.config.with(|config| {
                format!(
                    "{} 个观众组 · {} 个话题",
                    config.active_groups().count(),
                    config.active_topics().count()
                )
            })
        }),
    ))
}

fn card(icon: Icon, title: &str, detail: &str, foot: impl IntoView) -> impl IntoView {
    plate().children(col(SpacingStep::Lg).children((
        row_of(SpacingStep::Sm).children((
            widget(IconGlyph::new(icon).size(20.0)).bind(|glyph: &mut IconGlyph| {
                glyph.style.set_foreground(Some(SemanticColorRole::Accent));
            }),
            styled(
                title.to_string(),
                TypeRole::Heading,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            ),
        )),
        body(detail.to_string()),
        foot,
    )))
}

fn practice(ui: Ui) -> impl IntoView {
    card(
        icons::MESSAGES,
        "练习",
        "对着 Agent 观众讲故事、带话题。他们只对讲得好的内容有反应，讲完给你具体建议。",
        dynamic(ui.practice_blocker, move |blocker| {
            let (reason, label, place) = match blocker {
                None => {
                    return row_of(SpacingStep::Sm)
                        .children(press(
                            button("开始练习").kind(ButtonKind::Primary),
                            ui,
                            || Msg::Start(Mode::Practice),
                        ))
                        .into_any();
                }
                Some(PracticeBlocker::NoModel) => {
                    ("观众由模型扮演，需要先配置模型。", "配置模型", Place::Model)
                }
                Some(PracticeBlocker::NoAudience) => {
                    ("当前方案没有选观众组。", "选观众组", Place::Plan(None))
                }
            };
            col(SpacingStep::Md)
                .children((
                    note(reason),
                    row_of(SpacingStep::Sm).children(press(
                        button(label).kind(ButtonKind::Primary),
                        ui,
                        move || Msg::Open(Page::Manage(place.clone())),
                    )),
                ))
                .into_any()
        }),
    )
}

fn live(ui: Ui) -> impl IntoView {
    let connected = move || ui.credentials.with(|credentials| credentials.is_ready());
    card(
        icons::BROADCAST,
        "直播",
        "根据弹幕、你正在讲的内容和话题库，提示接下来可以怎么接。只有你看得到。",
        col(SpacingStep::Md).children((
            note("还没有连接 B 站直播间，提词只能参考你说的话。").visible(move || !connected()),
            row_of(SpacingStep::Sm).children((
                press(action("开始直播"), ui, || Msg::Start(Mode::Live)),
                press(action("连接直播间"), ui, || {
                    Msg::Open(Page::Manage(Place::Bilibili))
                })
                .visible(move || !connected()),
            )),
        )),
    )
}

/// 没有语音识别也能用，只是要打字。
fn voice(ui: Ui) -> impl IntoView {
    let missing =
        move || !guide::needed(ui) && ui.voice.with(|voice| voice.model != VoiceModel::Ready);
    missing.then_show(move || {
        row_of(SpacingStep::Md).children((
            note("还没有安装语音识别，现在只能打字输入你说的话。").flex_shrink(Some(1.0)),
            press(action("安装语音识别"), ui, || {
                Msg::Open(Page::Manage(Place::Voice))
            }),
        ))
    })
}

fn latest(ui: Ui) -> impl IntoView {
    let latest = computed(move || {
        ui.practices.with(|practices| {
            practices.first().map(|practice| {
                let goals = practice
                    .analysis
                    .as_ref()
                    .map(|analysis| analysis.goals.clone())
                    .unwrap_or_default();
                (practice.id, practice_label(practice), goals)
            })
        })
    });
    dynamic(latest, move |latest| {
        let Some((id, label, goals)) = latest.clone() else {
            return ().into_any();
        };
        let goals: Vec<_> = goals.into_iter().map(body).collect();
        let empty = goals.is_empty();
        col(SpacingStep::Md)
            .children((
                section("上次练习"),
                plate().children(col(SpacingStep::Md).children((
                    row_of(SpacingStep::Sm).children((
                        note(label),
                        widget(Stack::spacer()),
                        press(action("查看"), ui, move || {
                            Msg::Open(Page::Manage(Place::Practice(Some(id))))
                        }),
                    )),
                    (!empty).then(|| col(SpacingStep::Sm).children((section("这次试试"), goals))),
                ))),
            ))
            .into_any()
    })
}
