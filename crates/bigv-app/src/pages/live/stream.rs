//! 弹幕流。练习时弹幕是主要内容，直播时只作参考。

use super::{COLUMN, centered};
use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::{BilibiliStatus, Ui};
use crate::voice::Microphone;
use crate::widgets::{action, avatar, col, note, press, row_of, styled};
use bigv_core::transcript::{InteractionKind, Line, Source};
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, IntoView, computed, dynamic, icon_button, status_badge, widget,
};
use nana_ui::runtime::{
    AlignSpec, JustifySpec, LengthSpec, ScrollAxes, ScrollView, SemanticColorRole, Stack,
    StatusTone,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

pub fn practice(ui: Ui) -> impl IntoView {
    let empty = computed(move || ui.lines.with(Vec::is_empty));
    dynamic(empty, move |empty| {
        if *empty {
            return waiting(ui).into_any();
        }
        scroller(
            ui.lines
                .each(
                    |line| line.id,
                    move |line| {
                        if line.source.is_host() {
                            said(&line).into_any()
                        } else {
                            practice_row(ui, line).into_any()
                        }
                    },
                )
                .gap(14.0),
        )
        .into_any()
    })
}

pub fn live(ui: Ui) -> impl IntoView {
    let reactions = computed(move || {
        ui.lines.with(|lines| {
            let lines = lines.iter().filter(|line| !line.source.is_host());
            lines.cloned().collect::<Vec<_>>()
        })
    });
    let empty = computed(move || reactions.with(Vec::is_empty));
    dynamic(empty, move |empty| {
        if *empty {
            return no_danmaku(ui).into_any();
        }
        scroller(
            reactions
                .each(|line| line.id, |line| live_row(&line))
                .gap(8.0),
        )
        .into_any()
    })
}

/// 贴着底部、跟随最新内容的滚动区。
fn scroller(content: impl IntoView) -> impl IntoView {
    widget(ScrollView::fill(ScrollAxes::Vertical).follow_end(true)).children(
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
                    .max_width(COLUMN)
                    .padding_step(SpacingStep::Xl, SpacingStep::Xl),
            )
            .children(content),
        )),
    )
}

/// 练习时自己说的话只作背景。
fn said(line: &Line) -> impl IntoView + use<> {
    row_of(SpacingStep::Sm).children((
        (line.source == Source::EchoLive).then(|| status_badge("Echo-Live")),
        note(line.text.clone())
            .flex_shrink(Some(1.0))
            .min_width(Some(LengthSpec::Px(0.0))),
    ))
}

fn practice_row(ui: Ui, line: Line) -> impl IntoView {
    let known = {
        let name = line.name.clone();
        move || {
            ui.memory.with(|memory| {
                memory
                    .audience_profiles
                    .iter()
                    .any(|profile| profile.name == name)
            })
        }
    };
    let name = line.name.clone();
    row_of(SpacingStep::Md).children((
        avatar(&line.name, false),
        note(line.name).flex_shrink(Some(0.0)),
        styled(
            line.text,
            TypeRole::Heading,
            TextWeight::Medium,
            SemanticColorRole::Text,
        )
        .flex_shrink(Some(1.0))
        .min_width(Some(LengthSpec::Px(0.0))),
        paid_badge(line.kind, line.amount.as_deref()),
        icon_button(icons::USER_PLUS, "记为熟客，之后的练习会再出现")
            .compact(true)
            .on_activate(move || ui.send(Msg::RememberAudience(name.clone())))
            .visible(move || !known()),
    ))
}

fn live_row(line: &Line) -> impl IntoView + use<> {
    row_of(SpacingStep::Md).children((
        note(line.name.clone()).flex_shrink(Some(0.0)),
        styled(
            line.text.clone(),
            TypeRole::CardTitle,
            TextWeight::Regular,
            SemanticColorRole::Text,
        )
        .flex_shrink(Some(1.0))
        .min_width(Some(LengthSpec::Px(0.0))),
        paid_badge(line.kind, line.amount.as_deref()),
    ))
}

/// 礼物、SC、舰长的标签；普通弹幕没有。
fn paid_badge(kind: InteractionKind, amount: Option<&str>) -> Option<impl IntoView + use<>> {
    (kind != InteractionKind::Danmaku).then(|| {
        let label = match amount {
            Some(amount) => format!("{} {amount}", kind.label()),
            None => kind.label().to_string(),
        };
        status_badge(Arc::<str>::from(label)).tone(StatusTone::Warning)
    })
}

fn middle(content: impl IntoView) -> impl IntoView {
    widget(
        Stack::fill_column(0.0)
            .min_height(LengthSpec::Px(0.0))
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .padding(24.0),
    )
    .children(
        col(SpacingStep::Md)
            .bind(|stack: &mut Stack| {
                *stack = stack.clone().align(AlignSpec::Center).max_width(520.0);
            })
            .children(content),
    )
}

fn waiting(ui: Ui) -> impl IntoView {
    middle((
        styled(
            "观众已经进来了，开讲吧".to_string(),
            TypeRole::Heading,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        ),
        note(move || match ui.voice.get().microphone {
            Microphone::Listening | Microphone::Speaking => {
                "正在听你说话。没人说话也是反应。".to_string()
            }
            Microphone::Opening => "正在打开麦克风…".into(),
            Microphone::Off | Microphone::Failed(_) => "在下面输入你要说的话，回车发出。".into(),
        }),
    ))
}

fn no_danmaku(ui: Ui) -> impl IntoView {
    let missing = move || !ui.credentials.with(|credentials| credentials.is_ready());
    middle((
        note(move || match ui.bilibili.get() {
            BilibiliStatus::Connected(name, _) => format!("已连接 {name} 的直播间，还没有弹幕。"),
            BilibiliStatus::Connecting => "正在连接直播间…".into(),
            _ if missing() => "没有连接 B 站直播间，提词只参考你说的话。".into(),
            _ => "没有连接直播间。".into(),
        }),
        press(action("连接直播间"), ui, || {
            Msg::Open(Page::Manage(Place::Bilibili))
        })
        .visible(missing),
    ))
}
