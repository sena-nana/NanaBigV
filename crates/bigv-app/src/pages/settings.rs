//! 设置：左边分类，右边一次只看一类。

use crate::model::Msg;
use crate::ui::{EchoStatus, Task, Ui};
use crate::widgets::{
    action, choices, line_input, note, page, page_heading, press, rail_group, rail_row, row_of,
    setting, toggle, with_rail,
};
use bigv_core::config::{Appearance, LiveAssistConfig, OutputMode, Toggle};
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    GroupRow, IntoView, button, callout, column, dynamic, path_text, select, settings_group,
    signal, text_input, widget,
};
use nana_ui::runtime::{
    LengthSpec, NumberChanged, NumberInput, SelectOption, Stack, StatusTone, TextChanged, TextInput,
};
use nana_ui::theme::{SpacingRole, SpacingStep};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Section {
    Model,
    Output,
    Safety,
    EchoLive,
    Other,
}

const SECTIONS: [(Section, &str, &str); 5] = [
    (Section::Model, "生成模型", "写弹幕用的模型。"),
    (
        Section::Output,
        "输出与节奏",
        "多久说一次、说多少、怎么上屏。",
    ),
    (
        Section::Safety,
        "安全与质量",
        "按本地词表拦截，同时写进给模型的要求；含蓄的表达仍可能漏过，请以人工审核为准。",
    ),
    (
        Section::EchoLive,
        "Echo-Live",
        "接收主播打字的内容，补充主播语音。",
    ),
    (Section::Other, "外观与数据", "主题、演练和本机数据。"),
];

pub fn view(ui: Ui) -> impl IntoView {
    let shown = signal(Section::Model);
    let rows: Vec<_> = SECTIONS
        .into_iter()
        .map(|(section, label, _)| {
            rail_row(
                label.to_string(),
                String::new(),
                move || shown.get() == section,
                move || shown.set(section),
            )
        })
        .collect();
    with_rail(
        rail_group("设置", (), column().gap(2.0).children(rows)),
        dynamic(shown, move |shown| {
            let (_, title, summary) = SECTIONS
                .into_iter()
                .find(|(section, _, _)| section == shown)
                .unwrap_or(SECTIONS[0]);
            let content = match shown {
                Section::Model => model(ui).into_any(),
                Section::Output => output(ui).into_any(),
                Section::Safety => safety(ui).into_any(),
                Section::EchoLive => echo_live(ui).into_any(),
                Section::Other => other(ui).into_any(),
            };
            page((
                page_heading(title.to_string(), summary.to_string(), ()),
                widget(
                    Stack::column(0.0)
                        .gap_step(SpacingRole::GroupInPage)
                        .width(LengthSpec::Fill)
                        .max_width(760.0),
                )
                .children(content),
            ))
        }),
    )
}

fn safety(ui: Ui) -> impl IntoView {
    (
        switches(
            ui,
            "安全规则",
            |config| &mut config.safety.basic_rules,
            |config| &config.safety.basic_rules,
        ),
        switches(
            ui,
            "质量过滤",
            |config| &mut config.safety.quality_filters,
            |config| &config.safety.quality_filters,
        ),
    )
}

fn model(ui: Ui) -> impl IntoView {
    let provider = ui.provider.get_untracked();
    let key = signal(provider.api_key.clone());
    let model = signal(provider.model.clone());
    let choose = signal(None::<Arc<str>>);
    let models = move || match ui.models.get() {
        Task::Done(models) => models,
        _ => vec![],
    };
    let incomplete = move || {
        ui.provider
            .with(|provider| provider.base_url.trim().is_empty())
    };

    let status = move || match (ui.probe.get(), ui.models.get()) {
        (Task::Running, _) => ("正在测试连接…".to_string(), false),
        (Task::Failed(error), _) => (format!("连接失败：{error}"), true),
        (_, Task::Failed(error)) => (format!("获取模型列表失败：{error}"), true),
        (Task::Done(message), _) => (message, false),
        _ if !ui.model_ready.get() => (
            "未填完整时使用本地模板生成，内容固定、不会回应具体的话。".to_string(),
            false,
        ),
        _ => (String::new(), false),
    };
    settings_group(
        None,
        vec![
            setting(
                "接口地址",
                "OpenAI 兼容接口，例如 https://api.example.com/v1",
                line_input(provider.base_url, "https://", move |text| {
                    ui.edit_provider(|provider| provider.base_url = text);
                }),
            ),
            setting(
                "密钥",
                "保存在本机，只发给上面的地址",
                widget(TextInput::new("").secure(true))
                    .label(Some(Arc::from("密钥")))
                    .model(key)
                    .on(move |event: &TextChanged| {
                        let text = event.value.to_string();
                        ui.edit_provider(|provider| provider.api_key = text);
                    })
                    .width(Some(LengthSpec::Px(280.0))),
            ),
            setting(
                "模型",
                "",
                text_input()
                    .label(Some(Arc::from("模型")))
                    .model(model)
                    .on(move |event: &TextChanged| {
                        let text = event.value.to_string();
                        ui.edit_provider(|provider| provider.model = text);
                    })
                    .width(Some(LengthSpec::Px(280.0))),
            ),
            setting(
                "从列表选择",
                "",
                select()
                    .placeholder(Some(Arc::from("选择模型")))
                    .options(move || {
                        models()
                            .into_iter()
                            .map(|id| SelectOption::new(id.clone(), id))
                            .collect::<Vec<_>>()
                    })
                    .model(choose)
                    .on(move |event: &nana_ui::runtime::SelectChanged| {
                        let text = event.value.to_string();
                        model.set(text.clone());
                        ui.edit_provider(|provider| provider.model = text);
                    })
                    .width(Some(LengthSpec::Px(280.0))),
            )
            .visible(move || !models().is_empty()),
        ],
    )
    .footer(
        row_of(SpacingStep::Md).children((
            press(
                button("测试连接")
                    .kind(ButtonKind::Primary)
                    .disabled(move || !ui.model_ready.get())
                    .loading(move || ui.probe.get() == Task::Running),
                ui,
                || Msg::TestProvider,
            ),
            press(
                action("获取模型列表")
                    .disabled(incomplete)
                    .loading(move || ui.models.get() == Task::Running),
                ui,
                || Msg::ListModels,
            ),
            callout(icons::INFO_CIRCLE, StatusTone::Neutral, move || {
                let (text, failed) = status();
                if failed { String::new() } else { text }
            })
            .quiet(),
            callout(icons::ALERT_TRIANGLE, StatusTone::Danger, move || {
                let (text, failed) = status();
                if failed { text } else { String::new() }
            })
            .quiet(),
        )),
    )
}

fn number(
    ui: Ui,
    label: &str,
    hint: &str,
    unit: &str,
    initial: f64,
    (min, max): (f64, f64),
    set: fn(&mut LiveAssistConfig, u16),
) -> GroupRow {
    setting(
        label,
        hint,
        widget(
            NumberInput::new(initial)
                .range(min, max)
                .label(label)
                .unit(unit)
                .steppers(true),
        )
        .on(move |event: &NumberChanged| {
            let value = event.value.clamp(min, max) as u16;
            ui.edit_config(move |config| set(config, value));
        })
        .width(Some(LengthSpec::Px(140.0))),
    )
}

fn output(ui: Ui) -> impl IntoView {
    let safety = ui.config.with_untracked(|config| config.safety.clone());
    settings_group(
        None,
        vec![
            setting(
                "输出方式",
                "自动上屏时，有风险标签和模拟付费的仍要人工审核",
                choices(
                    &OutputMode::ALL.map(|mode| (mode, mode.label())),
                    move || ui.config.with(|config| config.safety.output_mode),
                    move |mode| ui.edit_config(move |config| config.safety.output_mode = mode),
                ),
            ),
            number(
                ui,
                "每分钟最多生成",
                "冷场救急按钮不受限",
                "条",
                f64::from(safety.max_generated_per_minute),
                (1.0, 30.0),
                |config, value| config.safety.max_generated_per_minute = value as u8,
            ),
            number(
                ui,
                "同一话题最多连续",
                "达到后换下一张话题卡，只有一张时歇一轮",
                "条",
                f64::from(safety.max_consecutive_per_topic),
                (1.0, 10.0),
                |config, value| config.safety.max_consecutive_per_topic = value as u8,
            ),
            number(
                ui,
                "安静多久自动救场",
                "0 表示不自动救场，否则最少 15 秒",
                "秒",
                f64::from(safety.silence_trigger_seconds),
                (0.0, 300.0),
                |config, value| config.safety.silence_trigger_seconds = value,
            ),
            toggle(
                "模拟礼物",
                "",
                move || ui.config.with(|config| config.safety.channels.gift),
                move |on| ui.edit_config(move |config| config.safety.channels.gift = on),
            ),
            toggle(
                "模拟 SC",
                "",
                move || ui.config.with(|config| config.safety.channels.super_chat),
                move |on| ui.edit_config(move |config| config.safety.channels.super_chat = on),
            ),
            toggle(
                "模拟舰长",
                "",
                move || ui.config.with(|config| config.safety.channels.membership),
                move |on| ui.edit_config(move |config| config.safety.channels.membership = on),
            ),
        ],
    )
}

fn switches(
    ui: Ui,
    title: &str,
    edit: fn(&mut LiveAssistConfig) -> &mut Vec<Toggle>,
    read: fn(&LiveAssistConfig) -> &Vec<Toggle>,
) -> impl IntoView {
    let rows = ui.config.with_untracked(|config| {
        read(config)
            .iter()
            .map(|entry| {
                let (checked_id, id) = (entry.id.clone(), entry.id.clone());
                toggle(
                    entry.label.clone(),
                    "",
                    move || {
                        ui.config.with(|config| {
                            read(config)
                                .iter()
                                .any(|entry| entry.id == checked_id && entry.enabled)
                        })
                    },
                    move |on| {
                        let id = id.clone();
                        ui.edit_config(move |config| {
                            if let Some(entry) =
                                edit(config).iter_mut().find(|entry| entry.id == id)
                            {
                                entry.enabled = on;
                            }
                        });
                    },
                )
            })
            .collect()
    });
    settings_group(Some(title.into()), rows)
}

fn echo_live(ui: Ui) -> impl IntoView {
    let settings = ui.settings.get_untracked();
    let open = move || {
        matches!(
            ui.echo.get(),
            EchoStatus::Connecting | EchoStatus::Connected { .. }
        )
    };
    let status = move || match ui.echo.get() {
        EchoStatus::Off => "未连接".to_string(),
        EchoStatus::Connecting => "连接中…".into(),
        EchoStatus::Connected {
            received,
            discarded,
            last_discard,
        } => {
            let mut text = format!("已连接，收到 {received} 条文本，忽略 {discarded} 条");
            if let Some(reason) = last_discard {
                text.push_str(&format!("（最近：{reason}）"));
            }
            text
        }
        EchoStatus::Failed(error) => error,
    };
    settings_group(
        None,
        vec![
            setting(
                "地址",
                "补充主播打字内容；主播一分钟内说过话时不单独触发互动",
                line_input(settings.echo_live_url, "ws://127.0.0.1:3000", move |text| {
                    ui.edit_settings(|settings| settings.echo_live_url = text);
                }),
            ),
            toggle(
                "启动时自动连接",
                "",
                move || ui.settings.with(|settings| settings.echo_live_auto_connect),
                move |on| ui.edit_settings(move |settings| settings.echo_live_auto_connect = on),
            ),
        ],
    )
    .footer(row_of(SpacingStep::Md).children((
        press(action("连接"), ui, || Msg::ConnectEchoLive).visible(move || !open()),
        press(action("断开"), ui, || Msg::DisconnectEchoLive).visible(open),
        note(status),
    )))
}

fn other(ui: Ui) -> impl IntoView {
    settings_group(
        None,
        vec![
            setting(
                "外观",
                "",
                choices(
                    &[(Appearance::Dark, "深色"), (Appearance::Light, "浅色")],
                    move || ui.settings.with(|settings| settings.appearance),
                    move |value| ui.edit_settings(move |settings| settings.appearance = value),
                ),
            ),
            setting(
                "演练",
                "用一段预设台词走一遍完整流程，不写入长期记忆",
                press(
                    action("开始演练").disabled(move || ui.session.get().is_some()),
                    ui,
                    || Msg::StartDemo,
                ),
            ),
            setting(
                "数据目录",
                "",
                path_text(move || Arc::<str>::from(ui.data_dir.get())),
            ),
            setting("版本", "", note(env!("CARGO_PKG_VERSION"))),
        ],
    )
}
