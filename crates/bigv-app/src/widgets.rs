//! 各页面共用的小部件。

use crate::model::Msg;
use crate::ui::Ui;
use nana_ui::ButtonKind;
use nana_ui::core::shared::Shared;
use nana_ui::runtime::view::{
    EachExt, El, GroupRow, IntoProp, IntoView, SettingsRowElExt, SliderElExt, StyledComponent,
    button, chip, divider, group_row_on_line, segmented, segmented_option, settings_row, signal,
    slider, switch, text_input, widget,
};
use nana_ui::runtime::{
    AlignSpec, Button, DisplaySpec, GridRepeatAuto, GridTrack, GridTrackListUnsupported,
    JustifySpec, LengthSpec, RangeChanged, ScrollAxes, ScrollView, SemanticColorRole, Stack, Text,
    TextArea, TextChanged, TextInput, TextSubmitted,
};
use nana_ui::theme::{RadiusTier, SpacingRole, SpacingStep, TextWeight, TypeRole};
use nana_ui::widgets::ChipDismissed;
use std::sync::Arc;

const FIELD_WIDTH: f32 = 280.0;

pub fn col(gap: SpacingStep) -> El<Stack> {
    widget(
        Stack::column(0.0)
            .gap_step(gap)
            .width(LengthSpec::Fill)
            .min_width(LengthSpec::Px(0.0)),
    )
}

/// 行内占满剩余宽度的一列。
pub fn grow_col(gap: SpacingStep) -> El<Stack> {
    widget(
        Stack::column(0.0)
            .gap_step(gap)
            .grow(1.0)
            .shrink(1.0)
            .min_width(LengthSpec::Px(0.0)),
    )
}

pub fn row_of(gap: SpacingStep) -> El<Stack> {
    widget(
        Stack::row(0.0)
            .gap_step(gap)
            .width(LengthSpec::Fill)
            .min_width(LengthSpec::Px(0.0))
            .align(AlignSpec::Center),
    )
}

/// 按可用宽度自动排列的等宽格子，每格至少 `min` 宽。
pub fn grid(min: f32) -> El<Stack> {
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Fill)
            .gap_step(SpacingStep::Lg)
            .align(AlignSpec::Stretch)
            .with_layout(|layout| {
                layout.display = Some(DisplaySpec::Grid);
                layout.grid.columns_repeat = Some(Shared::new(GridRepeatAuto {
                    kind: GridTrackListUnsupported::RepeatAutoFit,
                    tracks: vec![GridTrack::MinMax {
                        min_px: min,
                        fr: 1.0,
                        max_px: None,
                    }],
                    ..GridRepeatAuto::default()
                }));
            }),
    )
}

/// 放得下就排成一行，放不下就换行。
pub fn wrapping(gap: SpacingStep) -> El<Stack> {
    widget(
        Stack::row(0.0)
            .gap_step(gap)
            .width(LengthSpec::Fill)
            .align(AlignSpec::Center)
            .wrap(true),
    )
}

// ---- 管理页骨架 ----

const HEADER_HEIGHT: f32 = 56.0;

/// 固定的标题栏，下面是限宽、可滚动的内容。
pub fn page(
    title: impl IntoProp<String>,
    summary: impl IntoProp<String>,
    tools: impl IntoView,
    content: impl IntoView,
) -> impl IntoView {
    widget(
        Stack::column(0.0)
            .height(LengthSpec::Fill)
            .grow(1.0)
            .shrink(1.0)
            .min_width(LengthSpec::Px(0.0))
            .min_height(LengthSpec::Px(0.0)),
    )
    .children((
        widget(
            Stack::row(0.0)
                .width(LengthSpec::Fill)
                .height(LengthSpec::Px(HEADER_HEIGHT))
                .shrink(0.0)
                .gap_step(SpacingStep::Sm)
                .align(AlignSpec::Center)
                .surface(SemanticColorRole::Surface)
                .padding_step(SpacingStep::Xxxl, SpacingStep::Md),
        )
        .children((
            styled(
                title,
                TypeRole::Heading,
                TextWeight::Semibold,
                SemanticColorRole::Text,
            )
            .bind(|text: &mut Text| *text = text.clone().truncating())
            .flex_grow(Some(1.0))
            .flex_shrink(Some(1.0))
            .min_width(Some(LengthSpec::Px(0.0))),
            tools,
        )),
        divider(),
        scroll(
            widget(
                Stack::column(0.0)
                    .width(LengthSpec::Fill)
                    .max_width(1080.0)
                    .gap_step(SpacingRole::GroupInPage)
                    .padding_step(SpacingStep::Xxxl, SpacingStep::Xxl),
            )
            .children((note(summary), content)),
        ),
    ))
}

/// 标题在上的一组内容。
pub fn block(title: impl IntoProp<String>, content: impl IntoView) -> impl IntoView {
    col(SpacingStep::Md).children((section(title), content))
}

/// 抬起在页面底色上的一块内容。
pub fn plate() -> El<Stack> {
    widget(
        Stack::column(0.0)
            .width(LengthSpec::Fill)
            .shrink(0.0)
            .padding_step(SpacingStep::Xl, SpacingStep::Lg)
            .surface(SemanticColorRole::Surface)
            .border(SemanticColorRole::BorderSoft, 1.0)
            .radius(RadiusTier::Lg),
    )
}

/// 用名字首字代表一位观众；熟客用强调色。
pub fn avatar(name: &str, regular: bool) -> impl IntoView + use<> {
    let (fill, color) = if regular {
        (SemanticColorRole::Accent, SemanticColorRole::AccentText)
    } else {
        (SemanticColorRole::Selected, SemanticColorRole::AccentOnSoft)
    };
    let initial = name.chars().next().map(String::from).unwrap_or_default();
    widget(
        Stack::row(0.0)
            .width(LengthSpec::Px(AVATAR))
            .height(LengthSpec::Px(AVATAR))
            .shrink(0.0)
            .align(AlignSpec::Center)
            .justify(JustifySpec::Center)
            .surface(fill)
            .radius(RadiusTier::Full),
    )
    .children(styled(initial, TypeRole::Hint, TextWeight::Semibold, color))
}

const AVATAR: f32 = 24.0;

/// 占满剩余高度的纵向滚动区。
pub fn scroll(content: impl IntoView) -> impl IntoView {
    widget(ScrollView::fill(ScrollAxes::Vertical)).children(content)
}

/// 正文，自动换行。
pub fn body(value: impl IntoProp<String>) -> El<Text> {
    styled(
        value,
        TypeRole::Body,
        TextWeight::Regular,
        SemanticColorRole::Text,
    )
}

/// 次要说明，自动换行。
pub fn note(value: impl IntoProp<String>) -> El<Text> {
    styled(
        value,
        TypeRole::Meta,
        TextWeight::Regular,
        SemanticColorRole::Muted,
    )
}

/// 分区标题。
pub fn section(value: impl IntoProp<String>) -> El<Text> {
    styled(
        value,
        TypeRole::Meta,
        TextWeight::Semibold,
        SemanticColorRole::Muted,
    )
}

pub fn styled(
    value: impl IntoProp<String>,
    role: TypeRole,
    weight: TextWeight,
    color: SemanticColorRole,
) -> El<Text> {
    widget(
        Text::new("")
            .role(role)
            .weight(weight)
            .color(color)
            .nowrap(false),
    )
    .value(value)
}

/// 次要操作按钮；主要操作用 `button(..).kind(Primary)`。
pub fn action(label: &'static str) -> El<Button> {
    button(label).kind(ButtonKind::Subtle)
}

/// 点击时发出消息的按钮。
pub fn press<K>(
    button: El<Button, K>,
    ui: Ui,
    message: impl Fn() -> Msg + Send + 'static,
) -> El<Button, K> {
    button.on_activate(move || ui.send(message()))
}

/// 单选分段。
pub fn choices<T, Current, Choose>(
    options: &[(T, &'static str)],
    current: Current,
    choose: Choose,
) -> impl IntoView + use<T, Current, Choose>
where
    T: Copy + PartialEq + Send + 'static,
    Current: Fn() -> T + Clone + Send + 'static,
    Choose: Fn(T) + Clone + Send + 'static,
{
    let options: Vec<_> = options
        .iter()
        .map(|(value, label)| {
            let (value, current, choose) = (*value, current.clone(), choose.clone());
            segmented_option(*label)
                .selected(move || current() == value)
                .on_select(move || choose(value))
        })
        .collect();
    segmented().children(options)
}

// ---- 表单行 ----

pub fn setting(
    label: impl Into<String>,
    hint: impl Into<String>,
    control: impl IntoView,
) -> GroupRow {
    let hint: String = hint.into();
    let row = settings_row(label.into());
    group_row_on_line(if hint.is_empty() {
        row.control(control).into_any()
    } else {
        row.hint(Some(Arc::from(hint))).control(control).into_any()
    })
}

pub fn toggle(
    label: impl Into<String>,
    hint: impl Into<String>,
    checked: impl Fn() -> bool + Send + 'static,
    change: impl Fn(bool) + Send + 'static,
) -> GroupRow {
    setting(
        label,
        hint,
        switch("")
            .checked(checked)
            .on_change(move |event| change(event.checked)),
    )
}

/// 单行文本。`initial` 只在创建时读取，之后以输入内容为准。
pub fn line_input(
    initial: String,
    placeholder: &str,
    change: impl Fn(String) + Send + 'static,
) -> El<TextInput> {
    let value = signal(initial);
    text_input()
        .placeholder(Arc::from(placeholder))
        .model(value)
        .on(move |event: &TextChanged| change(event.value.to_string()))
        .width(Some(LengthSpec::Px(FIELD_WIDTH)))
}

/// 多行文本。
pub fn paragraph(
    initial: String,
    placeholder: &str,
    change: impl Fn(String) + Send + 'static,
) -> El<TextArea> {
    let value = signal(initial);
    fill(widget(TextArea::new("").auto_grow(2, 6)))
        .placeholder(Arc::from(placeholder))
        .model(value)
        .on(move |event: &TextChanged| change(event.value.to_string()))
}

/// 标签在上、占满一格的输入。
pub fn labeled(label: &str, control: impl IntoView) -> impl IntoView {
    col(SpacingStep::Sm).children((section(label.to_string()), control))
}

/// 词表：每个词一个标签，点叉删除，回车添加。
pub fn words<Change>(
    initial: &[String],
    placeholder: &str,
    change: Change,
) -> impl IntoView + use<Change>
where
    Change: Fn(Vec<String>) + Send + Sync + Clone + 'static,
{
    let items = signal(initial.to_vec());
    let draft = signal(String::new());
    let remove = {
        let change = change.clone();
        move |word: &str| {
            let mut next = items.get_untracked();
            next.retain(|entry| entry != word);
            items.set(next.clone());
            change(next);
        }
    };
    col(SpacingStep::Md).children((
        text_input()
            .label(Some(Arc::from(placeholder)))
            .placeholder(Arc::from(placeholder))
            .model(draft)
            .on_submit(move |event: &TextSubmitted| {
                let mut next = items.get_untracked();
                for word in event.value.split(['、', '，', ',']) {
                    let word = word.trim();
                    if !word.is_empty() && !next.iter().any(|entry| entry == word) {
                        next.push(word.to_string());
                    }
                }
                draft.set(String::new());
                items.set(next.clone());
                change(next);
            })
            .width(Some(LengthSpec::Fill)),
        items
            .each(String::clone, move |word| {
                let remove = remove.clone();
                chip(Arc::<str>::from(word.as_str()))
                    .bind(|chip| chip.dismissible = true)
                    .on(move |_: &ChipDismissed| remove(&word))
            })
            .container(wrapping(SpacingStep::Sm)),
    ))
}

/// 每行一项的列表。
pub fn lines(
    initial: &[String],
    placeholder: &str,
    change: impl Fn(Vec<String>) + Send + 'static,
) -> El<TextArea> {
    paragraph(initial.join("\n"), placeholder, move |text| {
        change(
            text.lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(String::from)
                .collect(),
        );
    })
}

/// 标签在上、控件占满一行的表单行。
pub fn tall(label: &str, hint: &str, control: impl IntoView) -> GroupRow {
    group_row_on_line(
        widget(
            Stack::column(0.0)
                .gap_step(SpacingStep::Sm)
                .width(LengthSpec::Fill)
                .padding(8.0),
        )
        .bind(|stack: &mut Stack| {
            let layout = stack.layout_mut();
            layout.padding_left = Some(LengthSpec::Px(0.0));
            layout.padding_right = Some(LengthSpec::Px(0.0));
        })
        .children((
            styled(
                label.to_string(),
                TypeRole::Body,
                TextWeight::Medium,
                SemanticColorRole::Text,
            ),
            (!hint.is_empty()).then(|| note(hint.to_string())),
            control,
        )),
    )
}

/// 0–100 的比例。
pub fn percent(
    label: &str,
    hint: &str,
    initial: u8,
    change: impl Fn(u8) + Send + 'static,
) -> GroupRow {
    setting(
        label,
        hint,
        slider(0.0, 100.0, 1.0)
            .accessible_name(Some(Arc::from(label)))
            .unit(Some(Arc::from("%")))
            .model(signal(f64::from(initial)))
            .on(move |event: &RangeChanged| change(event.value as u8))
            .width(Some(LengthSpec::Px(240.0))),
    )
}

fn fill<C: StyledComponent + nana_ui::runtime::ComponentView>(element: El<C>) -> El<C> {
    element.width(Some(LengthSpec::Fill))
}
