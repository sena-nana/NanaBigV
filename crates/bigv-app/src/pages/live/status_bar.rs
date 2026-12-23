//! 状态栏：左边是场次状态，右边的胶囊点开就能改方案、输出方式和连接。

use crate::model::Msg;
use crate::navigation::{Page, Place};
use crate::ui::{EchoStatus, Ui};
use crate::widgets::{action, col, note, press, row_of, styled};
use bigv_core::config::OutputMode;
use nana_ui::ButtonKind;
use nana_ui::core::Icon;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    EachExt, El, IntoView, action_menu, action_menu_item, button, computed, icon_button, popover,
    status_dot, widget,
};
use nana_ui::runtime::{
    ActionMenu, ActionMenuItem, AlignSpec, ControlSize, IconGlyph, LengthSpec, MenuItemMark,
    NodeStyle, Popover, PopoverAlignment, SemanticColorRole, Stack, StatusTone, Text,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::sync::Arc;

pub fn view(ui: Ui) -> impl IntoView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Xs)
            .align(AlignSpec::Center)
            .surface(SemanticColorRole::Surface)
            .padding_step(SpacingStep::Xl, SpacingStep::Sm),
    )
    .children((
        session(ui),
        widget(Stack::spacer()),
        plans(ui),
        output_mode(ui),
        model(ui),
        echo_live(ui),
        controls(ui),
        icon_button(icons::SETTINGS, "管理：方案、场次、记忆和设置")
            .on_activate(move || ui.send(Msg::Open(Page::Manage(Place::Plan(None))))),
    ))
}

pub fn session_state(ui: Ui) -> (&'static str, StatusTone) {
    match ui.session.get() {
        None => ("未开播", StatusTone::Neutral),
        Some(session) if session.paused => ("已暂停", StatusTone::Warning),
        Some(session) if session.demo => ("演练中", StatusTone::Info),
        Some(_) => ("直播中", StatusTone::Success),
    }
}

fn session(ui: Ui) -> impl IntoView {
    let quiet = move || {
        let talking = ui.session.get().is_some_and(|session| !session.paused);
        talking && ui.silence.get() >= 10
    };
    row_of(SpacingStep::Sm)
        .width(None::<LengthSpec>)
        .flex_shrink(Some(0.0))
        .children((
            status_dot().tone(move || session_state(ui).1),
            styled(
                move || {
                    format!("{} {}", session_state(ui).0, ui.elapsed.get())
                        .trim_end()
                        .to_string()
                },
                TypeRole::Body,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            ),
            note(move || format!("安静 {} 秒", ui.silence.get())).visible(quiet),
            note(move || format!("拦截 {}", ui.blocked.get()))
                .visible(move || ui.session.get().is_some() && ui.blocked.get() > 0),
        ))
}

fn controls(ui: Ui) -> impl IntoView {
    let live = move || ui.session.get().is_some();
    let paused = move || ui.session.get().is_some_and(|session| session.paused);
    let compact = |label, kind| {
        widget(
            nana_ui::runtime::Button::new(label)
                .kind(kind)
                .size(ControlSize::Small),
        )
    };
    (
        press(compact("开始直播", ButtonKind::Primary), ui, || {
            Msg::StartLive
        })
        // 时间线为空时，开播按钮在页面中央。
        .visible(move || !live() && !ui.turns.with(Vec::is_empty)),
        press(compact("继续", ButtonKind::Primary), ui, || {
            Msg::SetPaused(false)
        })
        .visible(paused),
        icon_button(icons::PLAYER_PAUSE, "暂停（P）")
            .on_activate(move || ui.send(Msg::SetPaused(true)))
            .visible(move || live() && !paused()),
        press(compact("结束", ButtonKind::Ghost), ui, || Msg::EndLive).visible(live),
    )
}

// ---- 胶囊 ----

/// 胶囊本身：有状态的画状态点，可选择的画图标和箭头。
fn capsule(mark: impl IntoView, label: impl IntoView, opens_menu: bool) -> impl IntoView {
    row_of(SpacingStep::Xs).width(None::<LengthSpec>).children((
        mark,
        label,
        opens_menu.then(|| glyph(icons::CHEVRON_DOWN)),
    ))
}

fn glyph(icon: Icon) -> El<IconGlyph> {
    widget(IconGlyph::new(icon).size(14.0)).bind(|glyph: &mut IconGlyph| {
        glyph.style.set_foreground(Some(SemanticColorRole::Muted));
    })
}

fn label(value: impl nana_ui::runtime::view::IntoProp<String>) -> El<Text> {
    styled(
        value,
        TypeRole::Meta,
        TextWeight::Medium,
        SemanticColorRole::Text,
    )
    .bind(|text: &mut Text| *text = text.clone().truncating())
}

fn dress(popover: &mut Popover) {
    let mut style = NodeStyle::default();
    style.set_control_padding_x(Some(ControlSize::Small.into()));
    popover.trigger_style = Some(style);
    popover.trigger_kind = Some(ButtonKind::Menu);
    popover.alignment = PopoverAlignment::End;
}

fn choice(menu: El<ActionMenuItem>, on: impl Fn() -> bool + Send + 'static) -> El<ActionMenuItem> {
    menu.bind(move |item: &mut ActionMenuItem| item.mark = MenuItemMark::Radio(on()))
}

fn plans(ui: Ui) -> impl IntoView {
    let plans = computed(move || {
        ui.config.with(|config| {
            let plans = config.plans.iter();
            plans
                .map(|plan| (plan.id.clone(), plan.title.clone()))
                .collect::<Vec<_>>()
        })
    });
    action_menu("切换方案")
        .bind(|menu: &mut ActionMenu| dress(&mut menu.popover))
        .trigger(capsule(
            glyph(icons::LAYOUT_LIST),
            label(move || ui.config.with(|config| config.current_plan().title.clone())).bind(
                |text: &mut Text| {
                    Arc::make_mut(&mut text.style.layout).max_width = Some(LengthSpec::Px(110.0));
                },
            ),
            true,
        ))
        .children(plans.each(
            |plan| plan.clone(),
            move |(id, title)| {
                let (current, target) = (id.clone(), id);
                choice(action_menu_item(Arc::<str>::from(title)), move || {
                    ui.config.with(|config| config.current_plan_id == current)
                })
                .on_activate(move || {
                    let id = target.clone();
                    ui.edit_config(move |config| config.current_plan_id = id);
                })
            },
        ))
}

fn output_mode(ui: Ui) -> impl IntoView {
    let mode = move || ui.config.with(|config| config.safety.output_mode);
    let items: Vec<_> = OutputMode::ALL
        .into_iter()
        .map(|entry| {
            choice(action_menu_item(entry.label()), move || mode() == entry).on_activate(
                move || ui.edit_config(move |config| config.safety.output_mode = entry),
            )
        })
        .collect();
    action_menu("输出方式")
        .bind(|menu: &mut ActionMenu| dress(&mut menu.popover))
        .trigger(capsule(
            glyph(icons::USER_CHECK),
            label(move || mode().label().to_string()),
            true,
        ))
        .children(items)
}

/// 弹层里的一段说明和操作。
fn panel(
    title: &'static str,
    detail: impl Fn() -> String + Send + 'static,
    actions: impl IntoView,
) -> impl IntoView {
    col(SpacingStep::Md).children((
        styled(
            title.to_string(),
            TypeRole::Body,
            TextWeight::Semibold,
            SemanticColorRole::Text,
        ),
        note(detail),
        row_of(SpacingStep::Sm).children(actions),
    ))
}

fn model(ui: Ui) -> impl IntoView {
    let state = move || {
        if ui.model_error.get().is_some() {
            ("模型出错", StatusTone::Danger)
        } else if ui.model_ready.get() {
            ("模型", StatusTone::Success)
        } else {
            ("本地模板", StatusTone::Warning)
        }
    };
    let detail = move || match (ui.model_error.get(), ui.model_ready.get()) {
        (Some(error), _) => format!("最近一次请求失败，已改用本地模板：{error}"),
        (None, true) => format!(
            "使用 {}",
            ui.provider.with(|provider| provider.model.clone())
        ),
        (None, false) => "还没有配置模型，内容来自固定模板，不会回应具体的话。".into(),
    };
    popover()
        .bind(dress)
        .accessible_name("生成模型状态")
        .trigger(capsule(
            status_dot().tone(move || state().1),
            label(move || state().0.to_string()),
            false,
        ))
        .children(panel(
            "生成模型",
            detail,
            press(action("去设置"), ui, || {
                Msg::Open(Page::Manage(Place::Model))
            }),
        ))
}

fn echo_live(ui: Ui) -> impl IntoView {
    let tone = move || match ui.echo.get() {
        EchoStatus::Off => StatusTone::Neutral,
        EchoStatus::Connecting => StatusTone::Info,
        EchoStatus::Connected { .. } => StatusTone::Success,
        EchoStatus::Failed(_) => StatusTone::Danger,
    };
    let detail = move || match ui.echo.get() {
        EchoStatus::Off => "未连接。它接收主播打字的内容，补充主播语音。".into(),
        EchoStatus::Connecting => "正在连接…".into(),
        EchoStatus::Connected { received, .. } => format!("已连接，收到 {received} 条文本。"),
        EchoStatus::Failed(error) => format!("连接断开：{error}"),
    };
    let open = move || {
        matches!(
            ui.echo.get(),
            EchoStatus::Connecting | EchoStatus::Connected { .. }
        )
    };
    popover()
        .bind(dress)
        .accessible_name("Echo-Live 状态")
        .trigger(capsule(
            status_dot().tone(tone),
            label("Echo-Live".to_string()),
            false,
        ))
        .children(panel(
            "Echo-Live",
            detail,
            (
                press(button("连接").kind(ButtonKind::Primary), ui, || {
                    Msg::ConnectEchoLive
                })
                .visible(move || !open()),
                press(action("断开"), ui, || Msg::DisconnectEchoLive).visible(open),
                press(action("去设置"), ui, || {
                    Msg::Open(Page::Manage(Place::EchoLive))
                }),
            ),
        ))
}
