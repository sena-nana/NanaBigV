//! 审核：输入卡片上方只放当前候选，其余排成一行。按钮贴着输入卡片，位置固定。

use super::{floating, paid_badge};
use crate::model::Msg;
use crate::ui::Ui;
use crate::widgets::{avatar, body, col, grow_col, note, press, row_of, section, styled};
use bigv_core::config::OutputMode;
use bigv_core::engine::Candidate;
use bigv_core::planner::InteractionKind;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, El, IntoView, WhenExt, callout, computed, dynamic, signal, status_badge, widget,
};
use nana_ui::runtime::{
    AlignSpec, Button, ControlSize, LengthSpec, SemanticColorRole, Stack, StatusTone, TextInput,
    TextSubmitted,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

/// 排队的候选最多露出几条，其余只计数。
const QUEUE_SHOWN: usize = 3;

pub fn view(ui: Ui) -> impl IntoView {
    let prompt_only = computed(move || {
        ui.config
            .with(|config| config.safety.output_mode == OutputMode::PromptOnly)
    });
    dynamic(prompt_only, move |prompt_only| {
        if *prompt_only {
            suggestions(ui).into_any()
        } else {
            review(ui).into_any()
        }
    })
}

/// 卡片上方的一行：左边说明，右边补充。
fn line(content: impl IntoView) -> impl IntoView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(SpacingStep::Sm)
            .align(AlignSpec::Center)
            .padding_xy(8.0, 0.0),
    )
    .children(content)
}

fn review(ui: Ui) -> impl IntoView {
    let focused = computed(move || {
        let id = ui.focused.get();
        let focused = ui
            .pending
            .with(|pending| pending.iter().find(|item| Some(item.id) == id).cloned());
        focused.map(|candidate| (candidate, ui.rewriting.get()))
    });
    let others = computed(move || {
        let id = ui.focused.get();
        let mut others = ui.pending.get();
        others.retain(|item| Some(item.id) != id);
        others
    });
    let next = computed(move || {
        others.with(|others| others.iter().take(QUEUE_SHOWN).cloned().collect::<Vec<_>>())
    });
    col(SpacingStep::Md).children((
        (move || !others.with(Vec::is_empty)).then_show(move || {
            line((
                section(move || format!("还有 {} 条", others.with(Vec::len)))
                    .flex_shrink(Some(0.0)),
                next.each(|item| item.id, move |item| queued(ui, &item))
                    .container(
                        row_of(SpacingStep::Xs)
                            .width(None::<LengthSpec>)
                            .flex_grow(Some(1.0))
                            .flex_shrink(Some(1.0)),
                    ),
                note("↑ ↓ 切换").flex_shrink(Some(0.0)),
            ))
        }),
        dynamic(focused, move |focused| match focused {
            Some((candidate, true)) => rewrite_card(ui, candidate.clone()).into_any(),
            Some((candidate, false)) => candidate_card(ui, candidate.clone()).into_any(),
            None => line(waiting(ui)).into_any(),
        }),
    ))
}

fn card() -> El<Stack> {
    widget(
        floating(SemanticColorRole::Accent)
            .gap_step(SpacingStep::Lg)
            .padding(14.0),
    )
}

fn who(candidate: &Candidate) -> impl IntoView + use<> {
    let mut about = vec![candidate.group_name.as_str(), candidate.reaction.label()];
    if candidate.local {
        about.push("本地模板");
    }
    let about = about.join(" · ");
    let tags: Vec<_> = candidate
        .tags
        .iter()
        .map(|tag| status_badge(Arc::<str>::from(tag.as_str())).tone(StatusTone::Warning))
        .collect();
    row_of(SpacingStep::Md).children((
        avatar(&candidate.audience_name, candidate.remembered),
        grow_col(SpacingStep::Xxs).children((
            styled(
                candidate.audience_name.clone(),
                TypeRole::Body,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            ),
            note(about),
        )),
        paid_badge(candidate.kind, candidate.amount.as_deref()),
        tags,
    ))
}

fn source(candidate: &Candidate) -> impl IntoView + use<> {
    note(if candidate.quote.is_empty() {
        candidate.trigger.clone()
    } else {
        format!("回应：{}", candidate.quote)
    })
}

/// 占满一行、按 `share` 分宽度的按钮，按键写在文字后面。
fn wide(label: &str, key: &str, kind: ButtonKind, share: f32) -> El<Button> {
    widget(
        Button::new(format!("{label} {key}"))
            .kind(kind)
            .size(ControlSize::Large),
    )
    .accessible_name(label.to_string())
    .width(Some(LengthSpec::Px(0.0)))
    .flex_grow(Some(share))
}

fn candidate_card(ui: Ui, candidate: Candidate) -> impl IntoView {
    let id = candidate.id;
    card().children((
        who(&candidate),
        styled(
            candidate.content.clone(),
            TypeRole::Display,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        ),
        source(&candidate),
        row_of(SpacingStep::Sm).children((
            press(
                wide("采用", "A", ButtonKind::Primary, 1.5),
                ui,
                move || Msg::Adopt(id),
            ),
            press(wide("改写", "E", ButtonKind::Subtle, 1.0), ui, || {
                Msg::BeginRewrite
            }),
            press(wide("忽略", "X", ButtonKind::Menu, 1.0), ui, move || {
                Msg::Ignore(id)
            }),
        )),
    ))
}

fn rewrite_card(ui: Ui, candidate: Candidate) -> impl IntoView {
    let draft = signal(candidate.content.clone());
    card().children((
        who(&candidate),
        widget(TextInput::new("").size(ControlSize::Large))
            .label(Some(Arc::from("改写内容")))
            .model(draft)
            .auto_focus_select()
            .invalid(move || ui.rewrite_error.get().is_some())
            .on_submit(move |event: &TextSubmitted| {
                ui.send(Msg::Rewrite(event.value.to_string()));
            })
            .width(Some(LengthSpec::Fill)),
        callout(icons::ALERT_TRIANGLE, StatusTone::Danger, move || {
            ui.rewrite_error.get().unwrap_or_default()
        })
        .quiet()
        .visible(move || ui.rewrite_error.get().is_some()),
        source(&candidate),
        row_of(SpacingStep::Sm).children((
            press(
                wide("上屏", "Enter", ButtonKind::Primary, 1.5),
                ui,
                move || Msg::Rewrite(draft.get_untracked()),
            ),
            press(wide("取消", "Esc", ButtonKind::Menu, 1.0), ui, || {
                Msg::CancelRewrite
            }),
        )),
    ))
}

/// 排队的一条：点一下就换成当前候选。
fn queued(ui: Ui, candidate: &Candidate) -> impl IntoView + use<> {
    let id = candidate.id;
    let mut label = format!("{}  {}", candidate.audience_name, candidate.content);
    if candidate.kind != InteractionKind::Danmaku {
        label.insert_str(0, &format!("[{}] ", candidate.kind.label()));
    }
    press(
        widget(
            Button::new(label)
                .kind(ButtonKind::Menu)
                .size(ControlSize::Small),
        ),
        ui,
        move || Msg::Focus(id),
    )
    .flex_shrink(Some(1.0))
    .min_width(Some(LengthSpec::Px(0.0)))
}

/// 没有候选时说明原因。
fn waiting(ui: Ui) -> impl IntoView {
    note(move || {
        let mode = ui.config.with(|config| config.safety.output_mode);
        match ui.session.get().map(|session| session.paused) {
            None => "开播后，观众的候选弹幕会出现在这里，由你决定是否上屏。",
            Some(true) => "已暂停，暂停期间不生成新的互动。",
            Some(false) if mode == OutputMode::AutoAssist => {
                "普通弹幕自动上屏；有风险标签或模拟付费的会停在这里。"
            }
            Some(false) => "主播说话后，候选会出现在这里。",
        }
        .to_string()
    })
}

// ---- 仅提词 ----

fn suggestions(ui: Ui) -> impl IntoView {
    let recent = computed(move || {
        ui.suggestions
            .with(|items| items.iter().take(SUGGESTIONS).cloned().collect::<Vec<_>>())
    });
    widget(
        floating(SemanticColorRole::BorderSoft)
            .gap_step(SpacingStep::Lg)
            .padding(14.0),
    )
    .children((
        row_of(SpacingStep::Sm).children((
            section("弹幕可能会问").flex_grow(Some(1.0)),
            note("只给主播参考，不会上屏"),
        )),
        (move || recent.with(Vec::is_empty)).then_show(|| note("主播说话后会列在这里。")),
        recent
            .each(
                |item| item.id,
                |item| {
                    row_of(SpacingStep::Md).children((
                        avatar(&item.audience_name, item.remembered),
                        body(item.content)
                            .flex_shrink(Some(1.0))
                            .min_width(Some(LengthSpec::Px(0.0))),
                    ))
                },
            )
            .gap(8.0),
    ))
}

const SUGGESTIONS: usize = 4;
