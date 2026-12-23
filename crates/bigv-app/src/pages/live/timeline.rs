//! 时间线：主播的话靠右，上屏的弹幕靠左，挂在它回应的那句下面。提词在最上方。

use super::{centered, paid_badge};
use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::Ui;
use crate::voice::{Microphone, VoiceModel};
use crate::widgets::{action, avatar, body, col, note, press, row_of, styled};
use bigv_core::clock::time_label;
use bigv_core::engine::ScreenItem;
use bigv_core::timeline::{Turn, TurnKind};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, IntoView, WhenExt, button, computed, divider, dynamic, icon_button, status_badge,
    widget,
};
use nana_ui::runtime::{
    AlignSpec, Button, ControlSize, IconGlyph, JustifySpec, LengthSpec, ScrollAxes, ScrollView,
    SemanticColorRole, Stack, StatusTone,
};
use nana_ui::theme::{RadiusTier, SpacingStep, TextWeight, TypeRole};

/// 主播的话最宽到这里再换行，左侧始终留出空白，与弹幕区分开。
const BUBBLE: f32 = 520.0;

pub fn view(ui: Ui) -> impl IntoView {
    let turns = computed(move || {
        let mut turns = ui.turns.get();
        // 没有内容可看的救场不占位置。
        turns.retain(|turn| {
            turn.kind != TurnKind::Rescue
                || ui
                    .screen
                    .with(|items| items.iter().any(|item| item.turn == turn.id))
        });
        turns
    });
    let empty = computed(move || turns.with(Vec::is_empty));
    dynamic(empty, move |empty| {
        if *empty {
            return welcome(ui).into_any();
        }
        widget(ScrollView::fill(ScrollAxes::Vertical).follow_end(true))
            .children(
                widget(
                    Stack::column(0.0)
                        .width(LengthSpec::Fill)
                        .min_height(LengthSpec::Percent(100.0))
                        .justify(JustifySpec::End),
                )
                .children(centered(
                    widget(
                        Stack::column(0.0)
                            .width(LengthSpec::Fill)
                            .padding_step(SpacingStep::Xxxl, SpacingStep::Xl),
                    )
                    .children(
                        turns
                            .each(|turn| turn.id, move |turn| turn_view(ui, turn))
                            .gap(20.0),
                    ),
                )),
            )
            .into_any()
    })
}

// ---- 提词 ----

pub fn prompter(ui: Ui) -> impl IntoView {
    let strip = || {
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Fill)
                .gap_step(SpacingStep::Md)
                .align(AlignSpec::Center)
                .padding_step(SpacingStep::Xl, SpacingStep::Sm),
        )
    };
    let content = dynamic(ui.prompter, move |prompter| {
        let Some(prompter) = prompter.clone() else {
            return strip()
                .children((
                    note("当前方案没有选话题卡，暂无提词。").flex_grow(Some(1.0)),
                    press(action("去选话题卡"), ui, || {
                        Msg::Open(Page::Manage(Place::Plan(None)))
                    }),
                ))
                .into_any();
        };
        let mut hint = prompter.talking_point;
        if !prompter.avoid.is_empty() {
            hint.push_str(&format!("（不宜：{}）", prompter.avoid.join("、")));
        }
        strip()
            .children((
                status_badge(prompter.stage.label()).tone(StatusTone::Info),
                styled(
                    prompter.title,
                    TypeRole::Body,
                    TextWeight::Semibold,
                    SemanticColorRole::Text,
                )
                .flex_shrink(Some(0.0)),
                note(hint)
                    .flex_grow(Some(1.0))
                    .flex_shrink(Some(1.0))
                    .min_width(Some(LengthSpec::Px(0.0))),
                (prompter.others > 0).then(|| {
                    press(
                        widget(
                            Button::new("换话题")
                                .kind(ButtonKind::Ghost)
                                .size(ControlSize::Small),
                        ),
                        ui,
                        || Msg::NextTopic,
                    )
                }),
            ))
            .into_any()
    });
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .surface(SemanticColorRole::Subtle),
    )
    .children((content, divider()))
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
    col(SpacingStep::Md).children((
        said(turn),
        (move || !shown.with(Vec::is_empty)).then_show(move || {
            shown
                .each(
                    |item| (item.id, item.memorable.is_some()),
                    move |item| shown_row(ui, item),
                )
                .gap(6.0)
        }),
    ))
}

/// 主播的一句话是靠右的气泡；救场没有对应的话，居中写明原因。
fn said(turn: Turn) -> impl IntoView {
    let time = note(time_label(turn.at)).flex_shrink(Some(0.0));
    if turn.kind == TurnKind::Rescue {
        return row_of(SpacingStep::Sm)
            .bind(|row: &mut Stack| *row = row.clone().justify(JustifySpec::Center))
            .children((time, note(turn.text).flex_shrink(Some(1.0))))
            .into_any();
    }
    row_of(SpacingStep::Md)
        .bind(|row: &mut Stack| *row = row.clone().justify(JustifySpec::End))
        .children((
            (turn.kind == TurnKind::EchoLive).then(|| status_badge("Echo-Live")),
            time,
            widget(
                Stack::column(0.0)
                    .shrink(1.0)
                    .min_width(LengthSpec::Px(0.0))
                    .width(LengthSpec::Shrink)
                    .max_width(BUBBLE)
                    .surface(SemanticColorRole::Selected)
                    .radius(RadiusTier::Lg)
                    .padding_step(SpacingStep::Xl, SpacingStep::Md),
            )
            .children(styled(
                turn.text,
                TypeRole::CardTitle,
                TextWeight::Medium,
                SemanticColorRole::Text,
            )),
        ))
        .into_any()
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
            .gap_step(SpacingStep::Lg)
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .padding(16.0),
    )
    .children((
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Px(48.0))
                .height(LengthSpec::Px(48.0))
                .align(AlignSpec::Center)
                .justify(JustifySpec::Center)
                .surface(SemanticColorRole::Selected)
                .radius(RadiusTier::Full),
        )
        .children(widget(IconGlyph::new(icons::BROADCAST).size(22.0)).bind(
            |glyph: &mut IconGlyph| {
                glyph
                    .style
                    .set_foreground(Some(SemanticColorRole::AccentOnSoft));
            },
        )),
        styled(
            move || {
                if idle() {
                    "准备好就开播"
                } else {
                    "说点什么吧"
                }
                .to_string()
            },
            TypeRole::Heading,
            TextWeight::Bold,
            SemanticColorRole::Text,
        ),
        body(move || {
            if idle() {
                plan()
            } else {
                match ui.voice.get().microphone {
                    Microphone::Listening | Microphone::Speaking => {
                        "正在听，主播说的话会出现在这里。".into()
                    }
                    Microphone::Opening => "正在打开麦克风…".into(),
                    Microphone::Off | Microphone::Failed(_) => {
                        "在下面输入主播刚说的话；点麦克风按钮可以自动识别。".into()
                    }
                }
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
                press(action("换方案"), ui, || {
                    Msg::Open(Page::Manage(Place::Plan(None)))
                }),
                press(action("启用语音识别"), ui, || {
                    Msg::Open(Page::Manage(Place::Voice))
                })
                .visible(move || ui.voice.with(|voice| voice.model != VoiceModel::Ready)),
            )),
    ))
}
