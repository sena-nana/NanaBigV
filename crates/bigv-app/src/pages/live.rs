//! 中控台：候选审核居中，左边是输入，右边是提词和已上屏。

use crate::model::Msg;
use crate::ui::{EchoStatus, Ui};
use crate::widgets::{
    action, body, choices, col, grow_col, note, press, row_of, scroll, section, styled,
};
use bigv_core::clock::time_label;
use bigv_core::config::OutputMode;
use bigv_core::context::{ContextEvent, ContextSourceKind};
use bigv_core::engine::{Candidate, ScreenItem};
use bigv_core::planner::{InteractionKind, Rescue};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, IntoView, WhenExt, button, callout, column, computed, divider, dynamic, empty_state,
    icon_button, kbd, signal, spinner, status_badge, text_input, widget,
};
use nana_ui::runtime::{
    Button, ControlSize, LengthSpec, ScrollAxes, ScrollView, SemanticColorRole, Stack, StatusTone,
    Text, TextInput, TextSubmitted,
};
use nana_ui::theme::{RadiusTier, SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

const INPUT_WIDTH: f32 = 248.0;
const OUTPUT_WIDTH: f32 = 268.0;

pub fn view(ui: Ui) -> impl IntoView {
    widget(Stack::fill_column(0.0)).children((
        status_bar(ui),
        divider(),
        notices(ui),
        widget(Stack::fill_row(0.0).min_height(LengthSpec::Px(0.0))).children((
            side(INPUT_WIDTH).children(input_column(ui)),
            widget(
                Stack::fill_column(0.0)
                    .min_width(LengthSpec::Px(0.0))
                    .surface(SemanticColorRole::Background),
            )
            .children(review_column(ui)),
            side(OUTPUT_WIDTH).children(output_column(ui)),
        )),
        divider(),
        rescue_bar(ui),
    ))
}

fn side(width: f32) -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(width))
            .height(LengthSpec::Fill)
            .min_height(LengthSpec::Px(0.0))
            .shrink(0.0)
            .surface(SemanticColorRole::Surface),
    )
}

// ---- 顶部状态 ----

fn status_bar(ui: Ui) -> impl IntoView {
    let live = move || ui.session.get().is_some();
    let state = move || match ui.session.get() {
        None => ("未开播", StatusTone::Neutral),
        Some(session) if session.paused => ("已暂停", StatusTone::Warning),
        Some(session) if session.demo => ("演练中", StatusTone::Info),
        Some(_) => ("直播中", StatusTone::Success),
    };
    let model = move || {
        if ui.model_error.get().is_some() {
            ("模型出错", StatusTone::Danger)
        } else if ui.model_ready.get() {
            ("模型就绪", StatusTone::Success)
        } else {
            ("本地模板", StatusTone::Warning)
        }
    };
    let echo = move || match ui.echo.get() {
        EchoStatus::Off => ("Echo-Live 未连接", StatusTone::Neutral),
        EchoStatus::Connecting => ("Echo-Live 连接中", StatusTone::Info),
        EchoStatus::Connected { .. } => ("Echo-Live 已连接", StatusTone::Success),
        EchoStatus::Failed(_) => ("Echo-Live 断开", StatusTone::Danger),
    };
    let badge = |state: Box<dyn Fn() -> (&'static str, StatusTone) + Send>| {
        let state = computed(state);
        status_badge(move || Arc::from(state.get().0)).tone(move || state.get().1)
    };
    let modes = OutputMode::ALL.map(|mode| (mode, mode.label()));
    let paused = move || ui.session.get().is_some_and(|session| session.paused);

    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Md)
            .align(nana_ui::runtime::AlignSpec::Center)
            .padding_step(SpacingStep::Xl, SpacingStep::Md),
    )
    .children((
        badge(Box::new(state)),
        widget(
            Text::new("")
                .role(TypeRole::Body)
                .weight(TextWeight::Semibold),
        )
        .value(ui.elapsed)
        .visible(live),
        badge(Box::new(model)),
        badge(Box::new(echo)),
        widget(Stack::spacer()),
        choices(
            &modes,
            move || ui.config.with(|config| config.safety.output_mode),
            move |mode| ui.edit_config(move |config| config.safety.output_mode = mode),
        ),
        press(button("开始直播").kind(ButtonKind::Primary), ui, || {
            Msg::StartLive
        })
        .visible(move || !live()),
        press(action("暂停"), ui, || Msg::SetPaused(true)).visible(move || live() && !paused()),
        press(button("继续").kind(ButtonKind::Primary), ui, || {
            Msg::SetPaused(false)
        })
        .visible(paused),
        press(action("结束"), ui, || Msg::EndLive).visible(live),
    ))
}

/// 只提示会让生成变差或停下的情况。
fn notices(ui: Ui) -> impl IntoView {
    let message = move || {
        let empty_plan = ui
            .config
            .with(|config| config.active_groups().next().is_none());
        if empty_plan {
            "当前方案没有选观众组，不会生成互动。请到“准备”里勾选。".to_string()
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
            .shrink(0.0)
            .padding_step(SpacingStep::Xl, SpacingStep::Sm),
    )
    .visible(move || !message().is_empty())
    .children(callout(icons::ALERT_TRIANGLE, StatusTone::Warning, message).quiet())
}

// ---- 左栏：输入 ----

fn input_column(ui: Ui) -> impl IntoView {
    let submit = move |text: &str| {
        if !text.trim().is_empty() {
            ui.send(Msg::Voice(text.to_string()));
            ui.voice_draft.set(String::new());
        }
    };
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Md)
            .padding(12.0),
    )
    .children((
        section("主播语音"),
        ui.events.map(Vec::is_empty).then_show(|| {
            note("还没有输入。语音识别尚未接入，先在下面输入主播刚说的话，或连接 Echo-Live。")
        }),
        widget(ScrollView::fill(ScrollAxes::Vertical).follow_end(true))
            .children(ui.events.each(|event| event.id, event_row).gap(10.0)),
        text_input()
            .label(Some(Arc::from("主播语音文本")))
            .placeholder(Arc::from("主播刚说的话，回车提交"))
            .model(ui.voice_draft)
            .on_submit(move |event: &TextSubmitted| submit(&event.value.to_string()))
            .width(Some(LengthSpec::Fill)),
    ))
}

fn event_row(event: ContextEvent) -> impl IntoView {
    let source = match event.source {
        ContextSourceKind::Voice => time_label(event.received_at),
        ContextSourceKind::EchoLive => format!("{} · Echo-Live", time_label(event.received_at)),
        ContextSourceKind::Vision => format!("{} · 视觉上下文", time_label(event.received_at)),
    };
    col(SpacingStep::Xxs).children((note(source), body(event.content)))
}

// ---- 中栏：审核 ----

fn review_column(ui: Ui) -> impl IntoView {
    let count = move || ui.pending.with(Vec::len);
    let focused = computed(move || {
        let id = ui.focused.get();
        ui.pending
            .with(|pending| pending.iter().find(|item| Some(item.id) == id).cloned())
    });
    let others = computed(move || {
        let id = ui.focused.get();
        ui.pending.with(|pending| {
            pending
                .iter()
                .filter(|item| Some(item.id) != id)
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(16.0),
    )
    .children((
        row_of(SpacingStep::Md).children((
            styled(
                move || format!("待审核 {}", count()),
                TypeRole::CardTitle,
                TextWeight::Bold,
                SemanticColorRole::Text,
            )
            .bind(|text| *text = text.clone().nowrap(true)),
            widget(Stack::spacer()),
            note(move || match ui.blocked.get() {
                0 => String::new(),
                count => format!("本场已拦截 {count} 条"),
            }),
        )),
        dynamic(
            move || {
                focused
                    .get()
                    .map(|candidate| (candidate, ui.rewriting.get()))
            },
            move |focused| match focused {
                Some((candidate, true)) => rewrite_card(ui, candidate.clone()).into_any(),
                Some((candidate, false)) => candidate_card(ui, candidate.clone()).into_any(),
                None => nothing_to_review(ui).into_any(),
            },
        ),
        (move || !others.with(Vec::is_empty)).then_show(|| section("接下来")),
        scroll(
            others
                .each(|item| item.id, move |item| queued_row(ui, item))
                .gap(4.0),
        ),
    ))
}

fn card() -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Lg)
            .padding(16.0)
            .surface(SemanticColorRole::Raised)
            .border(SemanticColorRole::BorderStrong, 1.0)
            .radius(RadiusTier::Lg),
    )
}

fn who(candidate: &Candidate) -> impl IntoView + use<> {
    let kind = kind_label(candidate.kind, candidate.amount.as_deref());
    let origin = if candidate.local {
        " · 本地模板"
    } else {
        ""
    };
    let tags: Vec<_> = candidate
        .tags
        .iter()
        .map(|tag| status_badge(Arc::<str>::from(tag.as_str())).tone(StatusTone::Warning))
        .collect();
    row_of(SpacingStep::Sm).children((
        (candidate.kind != InteractionKind::Danmaku)
            .then(|| status_badge(Arc::<str>::from(kind)).tone(StatusTone::Info)),
        note(format!(
            "{} · {} · {}{origin}",
            candidate.audience_name,
            candidate.group_name,
            candidate.reaction.label()
        ))
        .flex_grow(Some(1.0)),
        tags,
    ))
}

fn source(candidate: &Candidate) -> impl IntoView + use<> {
    let quote = if candidate.quote.is_empty() || candidate.trigger != "主播语音" {
        candidate.trigger.clone()
    } else {
        format!("回应：{}", candidate.quote)
    };
    note(quote)
}

fn candidate_card(ui: Ui, candidate: Candidate) -> impl IntoView {
    let id = candidate.id;
    card().children((
        who(&candidate),
        styled(
            candidate.content.clone(),
            TypeRole::Title,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        ),
        source(&candidate),
        row_of(SpacingStep::Sm).children((
            press(button("采用").kind(ButtonKind::Primary), ui, move || {
                Msg::Adopt(id)
            }),
            kbd("A"),
            press(action("改写"), ui, || Msg::BeginRewrite),
            kbd("E"),
            press(action("忽略"), ui, move || Msg::Ignore(id)),
            kbd("X"),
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
        .quiet(),
        source(&candidate),
        row_of(SpacingStep::Sm).children((
            press(button("上屏").kind(ButtonKind::Primary), ui, move || {
                Msg::Rewrite(draft.get_untracked())
            }),
            kbd("Enter"),
            press(action("取消"), ui, || Msg::CancelRewrite),
            kbd("Esc"),
        )),
    ))
}

fn queued_row(ui: Ui, candidate: Candidate) -> impl IntoView {
    use nana_ui::runtime::view::list_item;
    let id = candidate.id;
    let label = if candidate.kind == InteractionKind::Danmaku {
        candidate.content
    } else {
        format!(
            "[{}] {}",
            kind_label(candidate.kind, candidate.amount.as_deref()),
            candidate.content
        )
    };
    list_item(label)
        .detail(candidate.audience_name)
        .on_activate(move || ui.send(Msg::Focus(id)))
}

fn nothing_to_review(ui: Ui) -> impl IntoView {
    let state = move || {
        (
            ui.session.get().map(|session| session.paused),
            ui.config.with(|config| config.safety.output_mode),
        )
    };
    dynamic(state, move |state| {
        let (title, message) = match state {
            (None, _) => ("还没开播", "输入一句主播语音会自动开播，也可以先演练一遍。"),
            (Some(true), _) => ("已暂停", "暂停期间不生成新的互动。"),
            (_, OutputMode::ManualReview) => ("没有待审核的互动", "主播说话后，候选会出现在这里。"),
            (_, OutputMode::AutoAssist) => (
                "没有待审核的互动",
                "普通弹幕自动上屏；有风险标签或模拟付费的会停在这里。",
            ),
            (_, OutputMode::PromptOnly) => ("仅提词", "右侧会给出弹幕可能问的问题，不会上屏。"),
        };
        let idle = state.0.is_none();
        column().padding(Some(LengthSpec::Px(32.0))).children((
            empty_state(title).message(message.to_string()),
            idle.then(|| {
                row_of(SpacingStep::Sm).children((
                    widget(Stack::spacer()),
                    press(action("演练一遍"), ui, || Msg::StartDemo),
                    widget(Stack::spacer()),
                ))
            }),
        ))
    })
}

fn kind_label(kind: InteractionKind, amount: Option<&str>) -> String {
    match amount {
        Some(amount) => format!("{} {amount}", kind.label()),
        None => kind.label().to_string(),
    }
}

// ---- 右栏：提词与已上屏 ----

fn output_column(ui: Ui) -> impl IntoView {
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(12.0),
    )
    .children((
        dynamic(ui.prompter, move |prompter| {
            let Some(prompter) = prompter.clone() else {
                return col(SpacingStep::Sm)
                    .children((section("提词"), note("当前方案没有选话题卡。")))
                    .into_any();
            };
            let others = prompter.others;
            col(SpacingStep::Sm)
                .children((
                    row_of(SpacingStep::Sm).children((
                        section(format!("提词 · {}", prompter.stage.label())),
                        widget(Stack::spacer()),
                        (others > 0).then(|| {
                            press(
                                widget(
                                    Button::new("换话题")
                                        .kind(ButtonKind::Text)
                                        .size(ControlSize::Small),
                                ),
                                ui,
                                || Msg::NextTopic,
                            )
                        }),
                    )),
                    styled(
                        prompter.title,
                        TypeRole::CardTitle,
                        TextWeight::Semibold,
                        SemanticColorRole::Text,
                    ),
                    (!prompter.talking_point.is_empty()).then(|| body(prompter.talking_point)),
                    (!prompter.avoid.is_empty())
                        .then(|| note(format!("不宜：{}", prompter.avoid.join("、")))),
                ))
                .into_any()
        }),
        (move || !ui.suggestions.with(Vec::is_empty)).then_show(move || {
            col(SpacingStep::Sm).children((
                section("弹幕可能会问"),
                ui.suggestions
                    .each(|item| item.id, |item| body(item.content))
                    .gap(6.0),
            ))
        }),
        divider(),
        section(move || format!("已上屏 {}", ui.screen.with(Vec::len))),
        widget(ScrollView::fill(ScrollAxes::Vertical).follow_end(true)).children(
            ui.screen
                .each(
                    |item| (item.id, item.memorable.is_some()),
                    move |item| screen_row(ui, item),
                )
                .gap(8.0),
        ),
    ))
}

fn screen_row(ui: Ui, item: ScreenItem) -> impl IntoView {
    let id = item.id;
    let who = if item.kind == InteractionKind::Danmaku {
        item.audience_name.clone()
    } else {
        format!(
            "{} · {}",
            item.audience_name,
            kind_label(item.kind, item.amount.as_deref())
        )
    };
    row_of(SpacingStep::Sm).children((
        grow_col(SpacingStep::Xxs).children((note(who), body(item.content))),
        item.memorable.is_some().then(|| {
            icon_button(icons::USER_PLUS, "记为熟客，之后的场次会再出现")
                .compact(true)
                .on_activate(move || ui.send(Msg::RememberAudience(id)))
        }),
    ))
}

// ---- 底部：冷场救急 ----

fn rescue_bar(ui: Ui) -> impl IntoView {
    let disabled =
        move || ui.session.get().is_none_or(|session| session.paused) || ui.generating.get();
    let buttons: Vec<_> = Rescue::ALL
        .into_iter()
        .map(|rescue| {
            press(action(rescue.label()).disabled(disabled), ui, move || {
                Msg::Rescue(rescue)
            })
        })
        .collect();
    let live = move || ui.session.get().is_some_and(|session| !session.paused);
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Sm)
            .align(nana_ui::runtime::AlignSpec::Center)
            .padding_step(SpacingStep::Xl, SpacingStep::Md),
    )
    .children((
        section("冷场救急"),
        buttons,
        widget(Stack::spacer()),
        ui.generating.then_show(|| {
            row_of(SpacingStep::Sm)
                .width(None::<LengthSpec>)
                .children((spinner(), note("正在生成")))
        }),
        note(move || format!("已安静 {} 秒", ui.silence.get()))
            .visible(move || live() && ui.silence.get() >= 10),
    ))
}
