//! 时间线：每句话一段，上屏的弹幕挂在它回应的那句下面。

use super::{avatar, paid_badge};
use crate::model::Msg;
use crate::ui::{EchoStatus, Page, Ui};
use crate::widgets::{action, body, grow_col, note, press, row_of, styled};
use bigv_core::clock::time_label;
use bigv_core::engine::ScreenItem;
use bigv_core::timeline::{Turn, TurnKind};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, IntoView, WhenExt, button, computed, divider, dynamic, icon_button, spinner,
    status_badge, widget,
};
use nana_ui::runtime::{
    AlignSpec, Button, ControlSize, JustifySpec, LengthSpec, ScrollAxes, ScrollView,
    SemanticColorRole, Stack, StatusTone, TextInput, TextSubmitted,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

const TIME_WIDTH: f32 = 44.0;

pub fn view(ui: Ui) -> impl IntoView {
    let turns = computed(move || {
        let mut turns = ui.turns.get();
        // 没有内容可看的救场不占位置。
        turns.retain(|turn| {
            turn.kind != TurnKind::Rescue
                || ui
                    .screen
                    .with(|items| items.iter().any(|item| item.turn == turn.id))
                || ui
                    .pending
                    .with(|items| items.iter().any(|item| item.turn == turn.id))
        });
        turns
    });
    let empty = computed(move || turns.with(Vec::is_empty));
    widget(Stack::fill_column(0.0).min_height(LengthSpec::Px(0.0))).children((
        prompter(ui),
        divider(),
        dynamic(empty, move |empty| {
            if *empty {
                return welcome(ui).into_any();
            }
            let content = widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .min_height(LengthSpec::Percent(100.0))
                    .justify(JustifySpec::End)
                    .padding_step(SpacingStep::Xxxl, SpacingStep::Xxl),
            );
            widget(ScrollView::fill(ScrollAxes::Vertical).follow_end(true))
                .children(
                    content.children(
                        turns
                            .each(|turn| turn.id, move |turn| turn_view(ui, turn))
                            .gap(26.0),
                    ),
                )
                .into_any()
        }),
        composer(ui),
    ))
}

// ---- 提词 ----

fn prompter(ui: Ui) -> impl IntoView {
    let strip = || {
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Fill)
                .shrink(0.0)
                .gap_step(SpacingStep::Lg)
                .align(AlignSpec::Center)
                .padding_step(SpacingStep::Xxxl, SpacingStep::Lg)
                .surface(SemanticColorRole::Surface),
        )
    };
    dynamic(ui.prompter, move |prompter| {
        let Some(prompter) = prompter.clone() else {
            return strip()
                .children((
                    note("当前方案没有选话题卡，暂无提词。").flex_grow(Some(1.0)),
                    press(action("去准备"), ui, || Msg::Open(Page::Prepare)),
                ))
                .into_any();
        };
        let mut hint = prompter.talking_point;
        if !prompter.avoid.is_empty() {
            hint.push_str(&format!("（不宜：{}）", prompter.avoid.join("、")));
        }
        let others = prompter.others;
        strip()
            .children((
                grow_col(SpacingStep::Xs).children((
                    row_of(SpacingStep::Md).children((
                        status_badge(Arc::<str>::from(format!(
                            "提词 · {}",
                            prompter.stage.label()
                        )))
                        .tone(StatusTone::Info),
                        styled(
                            prompter.title,
                            TypeRole::CardTitle,
                            TextWeight::Bold,
                            SemanticColorRole::Text,
                        ),
                    )),
                    (!hint.is_empty()).then(|| body(hint)),
                )),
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
            ))
            .into_any()
    })
}

// ---- 话轮 ----

fn turn_view(ui: Ui, turn: Turn) -> impl IntoView {
    let id = turn.id;
    let shown = computed(move || {
        ui.screen.with(|items| {
            items
                .iter()
                .filter(|item| item.turn == id)
                .cloned()
                .collect::<Vec<_>>()
        })
    });
    let waiting = computed(move || {
        ui.pending
            .with(|items| items.iter().filter(|item| item.turn == id).count())
    });
    let said = match turn.kind {
        TurnKind::Rescue => note(turn.text).into_any(),
        kind => row_of(SpacingStep::Md)
            .children((
                styled(
                    turn.text,
                    TypeRole::CardTitle,
                    TextWeight::Semibold,
                    SemanticColorRole::Text,
                )
                .flex_shrink(Some(1.0))
                .min_width(Some(LengthSpec::Px(0.0))),
                (kind == TurnKind::EchoLive).then(|| status_badge("Echo-Live")),
            ))
            .into_any(),
    };
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(SpacingStep::Lg)
            .align(AlignSpec::Start),
    )
    .children((
        note(time_label(turn.at))
            .width(Some(LengthSpec::Px(TIME_WIDTH)))
            .flex_shrink(Some(0.0)),
        grow_col(SpacingStep::Md).children((
            said,
            (move || !shown.with(Vec::is_empty)).then_show(move || {
                shown
                    .each(
                        |item| (item.id, item.memorable.is_some()),
                        move |item| shown_row(ui, item),
                    )
                    .gap(6.0)
            }),
            (move || waiting.get() > 0).then_show(move || {
                row_of(SpacingStep::Sm).children(
                    status_badge(move || Arc::from(format!("{} 条待审核", waiting.get())))
                        .tone(StatusTone::Info),
                )
            }),
        )),
    ))
}

fn shown_row(ui: Ui, item: ScreenItem) -> impl IntoView {
    let id = item.id;
    let can_remember = item.memorable.is_some();
    row_of(SpacingStep::Md).children((
        avatar(&item.audience_name, false),
        note(item.audience_name).flex_shrink(Some(0.0)),
        body(item.content)
            .flex_shrink(Some(1.0))
            .min_width(Some(LengthSpec::Px(0.0))),
        paid_badge(item.kind, item.amount.as_deref()),
        can_remember.then(|| {
            icon_button(icons::USER_PLUS, "记为熟客，之后的场次会再出现")
                .compact(true)
                .on_activate(move || ui.send(Msg::RememberAudience(id)))
        }),
    ))
}

// ---- 空状态 ----

fn welcome(ui: Ui) -> impl IntoView {
    let idle = move || ui.session.get().is_none();
    let plan = move || {
        ui.config.with(|config| {
            format!(
                "当前方案：{} · {} 个观众组 · {} 张话题卡",
                config.current_plan().title,
                config.active_groups().count(),
                config.active_topics().count()
            )
        })
    };
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .padding(32.0),
    )
    .children((
        styled(
            move || {
                if idle() {
                    "准备好就开播"
                } else {
                    "说点什么吧"
                }
                .to_string()
            },
            TypeRole::Display,
            TextWeight::Bold,
            SemanticColorRole::Text,
        ),
        body(move || {
            if idle() {
                plan()
            } else {
                "语音识别尚未接入，先在下面输入主播刚说的话，或连接 Echo-Live。".into()
            }
        }),
        row_of(SpacingStep::Sm)
            .width(None::<LengthSpec>)
            .visible(idle)
            .children((
                press(button("开始直播").kind(ButtonKind::Primary), ui, || {
                    Msg::StartLive
                }),
                press(action("演练一遍"), ui, || Msg::StartDemo),
                press(action("换方案"), ui, || Msg::Open(Page::Prepare)),
            )),
    ))
}

// ---- 输入 ----

fn composer(ui: Ui) -> impl IntoView {
    let submit = move |text: &str| {
        if !text.trim().is_empty() {
            ui.send(Msg::Voice(text.to_string()));
            ui.voice_draft.set(String::new());
        }
    };
    let model = move || {
        if ui.model_error.get().is_some() {
            ("模型出错", StatusTone::Danger)
        } else if ui.model_ready.get() {
            ("模型就绪", StatusTone::Success)
        } else {
            ("使用本地模板", StatusTone::Warning)
        }
    };
    let echo = move || match ui.echo.get() {
        EchoStatus::Off => ("Echo-Live 未连接", StatusTone::Neutral),
        EchoStatus::Connecting => ("Echo-Live 连接中", StatusTone::Info),
        EchoStatus::Connected { .. } => ("Echo-Live 已连接", StatusTone::Success),
        EchoStatus::Failed(_) => ("Echo-Live 断开", StatusTone::Danger),
    };
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Md)
            .padding_step(SpacingStep::Xxxl, SpacingStep::Xl),
    )
    .children((
        widget(TextInput::new("").size(ControlSize::Large))
            .label(Some(Arc::from("主播语音文本")))
            .placeholder(Arc::from("主播刚说的话，回车提交"))
            .model(ui.voice_draft)
            .on_submit(move |event: &TextSubmitted| submit(&event.value.to_string()))
            .width(Some(LengthSpec::Fill)),
        row_of(SpacingStep::Sm).children((
            status_badge(move || Arc::from(model().0)).tone(move || model().1),
            status_badge(move || Arc::from(echo().0)).tone(move || echo().1),
            widget(Stack::spacer()),
            ui.generating.then_show(|| {
                row_of(SpacingStep::Sm)
                    .width(None::<LengthSpec>)
                    .children((spinner(), note("正在生成")))
            }),
        )),
    ))
}
