//! 管理界面：左边分组目录，右边一次只看一处。

use crate::model::Msg;
use crate::navigation::{Layer, Page, Place};
use crate::pages::live::session_state;
use crate::pages::{prepare, review, settings, voice};
use crate::ui::Ui;
use crate::widgets::{scroll, styled};
use bigv_core::analysis::Practice;
use bigv_core::config::LiveAssistConfig;
use nana_ui::core::Icon;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{El, IntoView, computed, dynamic, list_item, status_dot, widget};
use nana_ui::runtime::{
    ControlSize, Divider, IconGlyph, LengthSpec, ListItem, SemanticColorRole, SemanticPaint, Stack,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
use std::mem::discriminant;

const SIDEBAR_WIDTH: f32 = 200.0;

type Entry = (Icon, &'static str, Place);

const SECTIONS: [(&str, &[Entry]); 3] = [
    (
        "直播内容",
        &[
            (icons::LAYOUT_LIST, "方案", Place::Plan(None)),
            (icons::USERS, "观众组", Place::Groups(None)),
            (icons::CARDS, "话题库", Place::Topics(None)),
            (icons::NOTEBOOK, "梗库", Place::Script),
        ],
    ),
    (
        "回看",
        &[
            (icons::HISTORY, "练习记录", Place::Practice(None)),
            (icons::BRAIN, "长期记忆", Place::Memory(Layer::Host)),
        ],
    ),
    (
        "设置",
        &[
            (icons::MICROPHONE, "主播语音", Place::Voice),
            (icons::SPARKLES, "模型", Place::Model),
            (icons::ADJUSTMENTS, "练习节奏", Place::Pacing),
            (icons::SHIELD_CHECK, "安全与质量", Place::Safety),
            (icons::BRAND_BILIBILI, "B 站直播间", Place::Bilibili),
            (icons::KEYBOARD, "Echo-Live", Place::EchoLive),
            (icons::EYE, "视觉上下文", Place::Vision),
            (icons::WINDOW, "窗口与快捷键", Place::Window),
            (icons::PALETTE, "外观与数据", Place::General),
        ],
    ),
];

pub fn view(ui: Ui) -> impl IntoView {
    let place = computed(move || {
        let Page::Manage(place) = ui.page.get() else {
            return Place::Plan(None);
        };
        ui.config.with(|config| {
            ui.practices
                .with(|practices| settle(place, config, practices))
        })
    });
    widget(Stack::fill_row(0.0).min_height(LengthSpec::Px(0.0))).children((
        sidebar(ui, move || place.get()),
        widget(Divider::vertical()),
        dynamic(place, move |place| match place {
            Place::Plan(id) => prepare::plan(ui, id.as_deref()),
            Place::Groups(id) => prepare::groups(ui, id.clone()),
            Place::Topics(id) => prepare::topics(ui, id.clone()),
            Place::Script => prepare::script(ui),
            Place::Practice(id) => review::practice(ui, *id),
            Place::Memory(layer) => review::memory(ui, *layer),
            Place::Voice => voice::view(ui),
            Place::Model => settings::model(ui),
            Place::Pacing => settings::pacing(ui),
            Place::Safety => settings::safety(ui),
            Place::Bilibili => settings::bilibili(ui),
            Place::Vision => settings::vision(ui),
            Place::Window => settings::window(ui),
            Place::EchoLive => settings::echo_live(ui),
            Place::General => settings::general(ui),
        }),
    ))
}

/// 把“没指定”或已被删除的对象换成实际存在的一项。
fn settle(place: Place, config: &LiveAssistConfig, practices: &[Practice]) -> Place {
    fn pick(id: Option<String>, mut ids: impl Iterator<Item = String> + Clone) -> Option<String> {
        id.filter(|id| ids.clone().any(|entry| &entry == id))
            .or_else(|| ids.next())
    }
    match place {
        Place::Plan(id) => {
            let id = id.filter(|id| config.plans.iter().any(|plan| &plan.id == id));
            Place::Plan(Some(id.unwrap_or_else(|| config.current_plan_id.clone())))
        }
        Place::Groups(id) => {
            let ids = config.audience_groups.iter().map(|group| group.id.clone());
            Place::Groups(pick(id, ids))
        }
        Place::Topics(id) => {
            let ids = config.topic_cards.iter().map(|topic| topic.id.clone());
            Place::Topics(pick(id, ids))
        }
        // 新的在前，默认看最近一场。
        Place::Practice(id) => Place::Practice(
            id.filter(|id| practices.iter().any(|practice| practice.id == *id))
                .or_else(|| practices.first().map(|practice| practice.id)),
        ),
        place => place,
    }
}

// ---- 目录 ----

fn sidebar(ui: Ui, place: impl Fn() -> Place + Send + Copy + 'static) -> impl IntoView {
    let sections: Vec<_> = SECTIONS
        .iter()
        .map(|(title, rows)| {
            let rows: Vec<_> = rows
                .iter()
                .map(|(icon, label, target)| {
                    let (target, open) = (target.clone(), target.clone());
                    let waiting = matches!(target, Place::Memory(_));
                    let on = move || discriminant(&place()) == discriminant(&target);
                    let row = nav_row(*icon, label, on)
                        .on_activate(move || ui.send(Msg::Open(Page::Manage(open.clone()))));
                    if waiting {
                        row.detail(move || match ui.quarantined.with(Vec::len) {
                            0 => String::new(),
                            count => format!("{count} 待确认"),
                        })
                    } else {
                        row
                    }
                })
                .collect();
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .gap_step(SpacingStep::Xxs),
            )
            .children((
                widget(Stack::row(0.0).padding_xy(12.0, 4.0)).children(styled(
                    title.to_string(),
                    TypeRole::Hint,
                    TextWeight::Semibold,
                    SemanticColorRole::Muted,
                )),
                rows,
            ))
        })
        .collect();
    let back = move || ui.send(Msg::Open(Page::Live));
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Px(SIDEBAR_WIDTH))
            .height(LengthSpec::Fill)
            .min_height(LengthSpec::Px(0.0))
            .shrink(0.0)
            .gap_step(SpacingStep::Md)
            .padding(8.0)
            .surface(SemanticColorRole::Subtle),
    )
    .children((
        list_item("返回直播台")
            .leading(glyph(icons::ARROW_LEFT, || false))
            .on_activate(back),
        scroll(
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .gap_step(SpacingStep::Lg),
            )
            .children(sections),
        ),
        live_card(ui),
    ))
}

fn glyph(icon: Icon, selected: impl Fn() -> bool + Send + 'static) -> El<IconGlyph> {
    widget(IconGlyph::new(icon).size(16.0)).bind(move |glyph: &mut IconGlyph| {
        glyph.style.set_foreground(Some(if selected() {
            SemanticColorRole::AccentText
        } else {
            SemanticColorRole::Muted
        }));
    })
}

/// 选中的一行是实心强调色。
fn nav_row(
    icon: Icon,
    label: &str,
    selected: impl Fn() -> bool + Clone + Send + 'static,
) -> El<ListItem> {
    let on = selected.clone();
    let mut row = ListItem::new(label).size(ControlSize::Small);
    let solid = |background| SemanticPaint {
        background: Some(background),
        foreground: Some(SemanticColorRole::AccentText),
        ..SemanticPaint::default()
    };
    row.style.interaction.selected = solid(SemanticColorRole::Accent);
    row.style.interaction.selected_hovered = solid(SemanticColorRole::AccentStrong);
    row.style.interaction.selected_pressed = solid(SemanticColorRole::AccentStrong);
    widget(row).selected(selected).leading(glyph(icon, on))
}

/// 离开直播台时，仍然看得到场次状态。
fn live_card(ui: Ui) -> impl IntoView {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .gap_step(SpacingStep::Sm)
            .align(nana_ui::runtime::AlignSpec::Center)
            .padding_xy(12.0, 6.0),
    )
    .visible(move || ui.session.get().is_some())
    .children((
        status_dot().tone(move || session_state(ui).1),
        styled(
            move || format!("{} {}", session_state(ui).0, ui.elapsed.get()),
            TypeRole::Meta,
            TextWeight::Medium,
            SemanticColorRole::Text,
        )
        .flex_grow(Some(1.0)),
    ))
}
