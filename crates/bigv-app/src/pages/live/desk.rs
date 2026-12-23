//! 审核台：当前候选、排队的候选和救场。按钮位置固定，不看也能按。

use super::{avatar, paid_badge};
use crate::model::Msg;
use crate::ui::Ui;
use crate::widgets::{action, body, col, grow_col, note, press, row_of, scroll, section, styled};
use bigv_core::config::OutputMode;
use bigv_core::engine::Candidate;
use bigv_core::planner::Rescue;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, El, IntoView, WhenExt, callout, computed, divider, dynamic, list_item, signal,
    status_badge, widget,
};
use nana_ui::runtime::{
    Button, ControlSize, LengthSpec, SemanticColorRole, Stack, StatusTone, TextInput, TextSubmitted,
};
use nana_ui::theme::{RadiusTier, SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    let prompt_only = computed(move || {
        ui.config
            .with(|config| config.safety.output_mode == OutputMode::PromptOnly)
    });
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(18.0),
    )
    .children((
        dynamic(prompt_only, move |prompt_only| {
            if *prompt_only {
                suggestions(ui).into_any()
            } else {
                review(ui).into_any()
            }
        }),
        divider(),
        rescue(ui),
    ))
}

fn heading(title: &str, badge: impl IntoView, aside: impl IntoView) -> impl IntoView {
    row_of(SpacingStep::Md).children((
        styled(
            title.to_string(),
            TypeRole::Heading,
            TextWeight::Bold,
            SemanticColorRole::Text,
        ),
        badge,
        widget(Stack::spacer()),
        aside,
    ))
}

fn panel() -> El<Stack> {
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .min_height(LengthSpec::Px(0.0)),
    )
}

// ---- 审核 ----

fn review(ui: Ui) -> impl IntoView {
    let count = move || ui.pending.with(Vec::len);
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
    panel().children((
        heading(
            "待审核",
            status_badge(move || Arc::from(count().to_string()))
                .tone(StatusTone::Info)
                .visible(move || count() > 0),
            note(move || format!("本场拦截 {}", ui.blocked.get()))
                .visible(move || ui.blocked.get() > 0),
        ),
        dynamic(focused, move |focused| match focused {
            Some((candidate, true)) => rewrite_card(ui, candidate.clone()).into_any(),
            Some((candidate, false)) => candidate_card(ui, candidate.clone()).into_any(),
            None => nothing_to_review(ui).into_any(),
        }),
        (move || !others.with(Vec::is_empty)).then_show(|| {
            row_of(SpacingStep::Sm).children((
                section("接下来"),
                widget(Stack::spacer()),
                note("↑ ↓ 切换"),
            ))
        }),
        scroll(
            others
                .each(|item| item.id, move |item| queued_row(ui, item))
                .gap(2.0),
        ),
    ))
}

fn card() -> El<Stack> {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(16.0)
            .surface(SemanticColorRole::Subtle)
            .border(SemanticColorRole::BorderStrong, 1.0)
            .radius(RadiusTier::Lg),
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
            press(
                wide("忽略", "X", ButtonKind::Subtle, 1.0),
                ui,
                move || Msg::Ignore(id),
            ),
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
            press(wide("取消", "Esc", ButtonKind::Subtle, 1.0), ui, || {
                Msg::CancelRewrite
            }),
        )),
    ))
}

fn queued_row(ui: Ui, candidate: Candidate) -> impl IntoView {
    let id = candidate.id;
    list_item(candidate.content.clone())
        .bind(|row| row.auto_height = true)
        .leading(avatar(&candidate.audience_name, candidate.remembered))
        .content(col(SpacingStep::Xxs).children((
            body(candidate.content.clone()),
            note(candidate.audience_name.clone()),
        )))
        .trailing(
            widget(Stack::row(0.0))
                .children(paid_badge(candidate.kind, candidate.amount.as_deref())),
        )
        .on_activate(move || ui.send(Msg::Focus(id)))
}

fn nothing_to_review(ui: Ui) -> impl IntoView {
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
    panel().children((
        heading("弹幕可能会问", (), ()),
        note("仅提词模式：只给主播参考，不会上屏。"),
        scroll(
            ui.suggestions
                .each(
                    |item| item.id,
                    |item| {
                        row_of(SpacingStep::Md).children((
                            avatar(&item.audience_name, item.remembered),
                            styled(
                                item.content,
                                TypeRole::CardTitle,
                                TextWeight::Regular,
                                SemanticColorRole::Text,
                            )
                            .flex_shrink(Some(1.0))
                            .min_width(Some(LengthSpec::Px(0.0))),
                        ))
                    },
                )
                .gap(14.0),
        ),
    ))
}

// ---- 冷场救急 ----

fn rescue(ui: Ui) -> impl IntoView {
    let disabled =
        move || ui.session.get().is_none_or(|session| session.paused) || ui.generating.get();
    let buttons: Vec<_> = Rescue::ALL
        .into_iter()
        .map(|rescue| {
            press(
                action(rescue.label())
                    .disabled(disabled)
                    .width(Some(LengthSpec::Px(0.0)))
                    .flex_grow(Some(1.0)),
                ui,
                move || Msg::Rescue(rescue),
            )
        })
        .collect();
    col(SpacingStep::Md).flex_shrink(Some(0.0)).children((
        section("冷场救急"),
        row_of(SpacingStep::Sm).children(buttons),
    ))
}
