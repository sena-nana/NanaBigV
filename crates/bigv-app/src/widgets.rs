//! 各页面共用的小部件。

use crate::model::Msg;
use crate::ui::Ui;
use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    El, GroupRow, IntoProp, IntoView, SettingsRowElExt, SliderElExt, StyledComponent, button,
    group_row_on_line, segmented, segmented_option, settings_row, signal, slider, switch,
    text_input, widget,
};
use nana_ui::runtime::{
    AlignSpec, Button, LengthSpec, RangeChanged, ScrollAxes, ScrollView, SemanticColorRole, Stack,
    Text, TextArea, TextChanged, TextInput,
};
use nana_ui::theme::{SpacingStep, TextWeight, TypeRole};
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
