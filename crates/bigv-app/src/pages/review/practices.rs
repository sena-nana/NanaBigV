//! 一场练习：分析、改进点和完整文字稿。

use crate::model::{Msg, Removal};
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::widgets::{
    action, block, body, col, grid, grow_col, note, page, plate, press, row_of, section, styled,
};
use bigv_core::analysis::{Analysis, Area, Change, Point, Practice, Progress};
use bigv_core::clock::duration_label;
use bigv_core::engine::{AnalysisState, practice_label};
use bigv_core::transcript::{InteractionKind, Line};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, IntoView, button, callout, computed, dynamic, empty_state, select, signal, spinner,
    status_badge, widget,
};
use nana_ui::runtime::{
    AlignSpec, LengthSpec, SelectChanged, SelectOption, SemanticColorRole, Stack, StatusTone,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

const LIMITS: &str = "分析只看文字和停顿，听不出语气；Agent 观众的反应也不等于真实观众的反应。";

pub fn view(ui: Ui, id: Option<u64>) -> AnyView {
    let Some(id) = id else {
        return page(
            "练习记录".to_string(),
            String::new(),
            (),
            empty_state("还没有练习过").message(
                "练习结束后，文字稿、观众反应和分析会留在这里，最多 30 场。声音不保存。"
                    .to_string(),
            ),
        )
        .into_any();
    };
    let options = move || {
        ui.practices.with(|practices| {
            let option = |practice: &Practice| {
                SelectOption::new(practice.id.to_string(), practice_label(practice))
            };
            practices.iter().map(option).collect::<Vec<_>>()
        })
    };
    let picker = select()
        .label(Some(Arc::from("选择练习")))
        .options(options)
        .model(signal(Some(Arc::<str>::from(id.to_string()))))
        .on(move |event: &SelectChanged| {
            if let Ok(id) = event.value.parse() {
                ui.send(Msg::Open(Page::Manage(Place::Practice(Some(id)))));
            }
        })
        .width(Some(LengthSpec::Px(240.0)));
    let practice = computed(move || {
        ui.practices
            .with(|practices| practices.iter().find(|practice| practice.id == id).cloned())
    });
    page(
        "练习记录".to_string(),
        LIMITS.to_string(),
        (
            picker,
            press(action("删除"), ui, move || {
                Msg::AskRemoval(Removal::Practice(id))
            }),
        ),
        dynamic(practice, move |practice| match practice {
            None => ().into_any(),
            Some(practice) => (
                overview(practice),
                match &practice.analysis {
                    Some(analysis) => analysis_view(practice, analysis).into_any(),
                    None => pending(ui, practice).into_any(),
                },
                transcript(practice),
            )
                .into_any(),
        }),
    )
    .into_any()
}

/// 一行事实：讲了多久、来了多少反应、投入程度怎么变。
fn overview(practice: &Practice) -> impl IntoView + use<> {
    let reactions = practice
        .lines
        .iter()
        .filter(|line| !line.source.is_host())
        .count();
    let mut text = format!(
        "讲了 {} · 观众说了 {reactions} 句",
        duration_label(practice.duration_ms)
    );
    if let (Some((_, first)), Some((at, lowest)), Some((_, last))) = (
        practice.interest.first(),
        practice.interest.iter().min_by_key(|(_, value)| *value),
        practice.interest.last(),
    ) {
        text.push_str(&format!(
            " · 模拟观众的投入程度：开头 {first}，最低 {lowest}（{}），结束 {last}",
            duration_label(*at)
        ));
    }
    body(text)
}

/// 还没有分析：正在进行、失败、讲得太少，或还没有请求过。
fn pending(ui: Ui, practice: &Practice) -> impl IntoView + use<> {
    let id = practice.id;
    let worth = practice.worth_analysing();
    let state = computed(move || {
        ui.analyses.with(|analyses| {
            let found = analyses.iter().find(|(practice, _)| *practice == id);
            found.map(|(_, state)| state.clone())
        })
    });
    dynamic(state, move |state| {
        if !worth {
            return note("这场说的话太少，没有什么可以分析。").into_any();
        }
        let again = |label| {
            press(
                button(label)
                    .kind(ButtonKind::Primary)
                    .disabled(move || !ui.model_ready.get()),
                ui,
                move || Msg::Analyse(id),
            )
        };
        match state {
            Some(AnalysisState::Running) => row_of(SpacingStep::Sm)
                .children((
                    spinner(),
                    note("正在对照文字稿和观众反应，通常要几十秒。可以先去做别的。"),
                ))
                .into_any(),
            Some(AnalysisState::Failed(error)) => col(SpacingStep::Md)
                .children((
                    callout(
                        icons::ALERT_TRIANGLE,
                        StatusTone::Danger,
                        format!("分析失败：{error}"),
                    ),
                    row_of(SpacingStep::Sm).children(again("重新分析")),
                ))
                .into_any(),
            None => row_of(SpacingStep::Sm)
                .children((note("这场还没有分析。"), again("开始分析")))
                .into_any(),
        }
    })
}

fn analysis_view(practice: &Practice, analysis: &Analysis) -> impl IntoView + use<> {
    let areas: Vec<_> = Area::ALL
        .into_iter()
        .filter_map(|area| {
            let points: Vec<_> = analysis
                .points
                .iter()
                .filter(|point| point.area == area)
                .map(|point| point_view(practice, point))
                .collect();
            (!points.is_empty()).then(|| block(area.label(), col(SpacingStep::Md).children(points)))
        })
        .collect();
    let mut caveats = Vec::new();
    if analysis.dropped > 0 {
        caveats.push(format!(
            "有 {} 条建议在文字稿里找不到原话，没有显示。",
            analysis.dropped
        ));
    }
    if analysis.truncated {
        caveats.push("这场太长，中间一段没有参与分析。".into());
    }
    (
        (!analysis.goals.is_empty()).then(|| goals(&analysis.goals)),
        (!analysis.progress.is_empty()).then(|| progress(&analysis.progress)),
        areas,
        (!caveats.is_empty()).then(|| note(caveats.join(""))),
    )
}

fn goals(goals: &[String]) -> impl IntoView + use<> {
    let rows: Vec<_> = goals
        .iter()
        .enumerate()
        .map(|(index, goal)| {
            styled(
                format!("{}. {goal}", index + 1),
                TypeRole::CardTitle,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            )
        })
        .collect();
    block(
        "下次先改这几点",
        plate().children(col(SpacingStep::Md).children(rows)),
    )
}

fn progress(progress: &[Progress]) -> impl IntoView + use<> {
    let rows: Vec<_> = progress
        .iter()
        .map(|item| {
            let tone = match item.change {
                Change::Better => StatusTone::Success,
                Change::Same => StatusTone::Warning,
                Change::Unclear => StatusTone::Neutral,
            };
            row_of(SpacingStep::Md).children((
                status_badge(item.change.label()).tone(tone),
                grow_col(SpacingStep::Xxs)
                    .children((body(item.goal.clone()), note(item.note.clone()))),
            ))
        })
        .collect();
    block(
        "和上次比",
        plate().children(col(SpacingStep::Md).children(rows)),
    )
}

/// 左边是当时说的话和反应，右边是建议。窄了就上下排。
fn point_view(practice: &Practice, point: &Point) -> impl IntoView + use<> {
    let at = practice.line(point.line).map_or(0, |line| line.at);
    let reaction = point
        .reaction
        .and_then(|id| practice.line(id))
        .map(|line| note(format!("{}：{}", line.name, line.text)));
    let rewrite = (!point.rewrite.is_empty()).then(|| {
        col(SpacingStep::Xs).children((section("可以这样讲"), body(point.rewrite.clone())))
    });
    plate().children(
        grid(260.0)
            .bind(|grid| *grid = grid.clone().align(AlignSpec::Start))
            .children((
                col(SpacingStep::Sm).children((
                    row_of(SpacingStep::Sm).children((
                        note(duration_label(at)),
                        point
                            .good
                            .then(|| status_badge("保留").tone(StatusTone::Success)),
                    )),
                    styled(
                        format!("“{}”", point.quote),
                        TypeRole::CardTitle,
                        TextWeight::Medium,
                        SemanticColorRole::Text,
                    ),
                    reaction,
                )),
                col(SpacingStep::Md).children((body(point.comment.clone()), rewrite)),
            )),
    )
}

fn transcript(practice: &Practice) -> impl IntoView + use<> {
    let rows: Vec<_> = practice.lines.iter().map(line_view).collect();
    block(
        "文字稿",
        plate().children(col(SpacingStep::Sm).children(rows)),
    )
}

fn line_view(line: &Line) -> impl IntoView + use<> {
    let text = if line.source.is_host() {
        body(line.text.clone())
    } else {
        let paid = match (line.kind, &line.amount) {
            (InteractionKind::Danmaku, _) => String::new(),
            (kind, Some(amount)) => format!("［{} {amount}］", kind.label()),
            (kind, None) => format!("［{}］", kind.label()),
        };
        note(format!("{}{paid}：{}", line.name, line.text))
    };
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(SpacingStep::Lg)
            .align(AlignSpec::Start),
    )
    .children((
        note(duration_label(line.at))
            .min_width(Some(LengthSpec::Px(44.0)))
            .flex_shrink(Some(0.0)),
        text.flex_shrink(Some(1.0))
            .min_width(Some(LengthSpec::Px(0.0))),
    ))
}
