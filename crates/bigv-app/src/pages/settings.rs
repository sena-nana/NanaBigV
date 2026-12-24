//! 跨方案共用的设置，每类一页。

use crate::hotkeys::{Hotkey, SUPPORTED};
use crate::model::Msg;
use crate::screen;
use crate::ui::{BilibiliStatus, EchoStatus, Task, Ui};
use crate::update::UpdateStatus;
use crate::widgets::{action, choices, line_input, note, page, press, row_of, setting, toggle};
use bigv_core::config::{Appearance, LiveAssistConfig, Toggle};
use bigv_core::vault;
use nana_ui::ButtonKind;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    AnyView, GroupRow, IntoView, button, callout, path_text, select, settings_group, signal,
    text_input, widget,
};
use nana_ui::runtime::{
    LengthSpec, NumberChanged, NumberInput, SelectOption, Stack, StatusTone, TextChanged, TextInput,
};
use nana_ui::theme::{SpacingRole, SpacingStep};
use std::sync::Arc;

/// 密钥存在哪里。
const KEPT: &str = if vault::SUPPORTED {
    "存在系统凭据库，只发给上面的地址"
} else {
    "明文存在数据目录，只发给上面的地址"
};

pub fn model(ui: Ui) -> AnyView {
    form(
        "模型",
        "扮演观众、练后分析和提词都用它。你说的话和弹幕文字会发给它，观众昵称不发。",
        provider(ui),
    )
}

pub fn pacing(ui: Ui) -> AnyView {
    form(
        "练习节奏",
        "Agent 观众最多说多少、什么时候先开口。",
        rhythm(ui),
    )
}

pub fn safety(ui: Ui) -> AnyView {
    form(
        "安全与质量",
        "按本地词表拦截，同时写进给模型的要求；含蓄的表达仍可能漏过。",
        rules(ui),
    )
}

pub fn echo_live(ui: Ui) -> AnyView {
    form(
        "Echo-Live",
        "接收你打字的内容，和说的话一样算数。",
        connection(ui),
    )
}

pub fn general(ui: Ui) -> AnyView {
    form(
        "外观与数据",
        "主题、本机数据和更新。",
        (application(ui), updates(ui)),
    )
}

pub fn bilibili(ui: Ui) -> AnyView {
    form(
        "B 站直播间",
        "直播时读取弹幕、礼物、SC 和舰长，只读，不代发。弹幕不保存，昵称只显示在这里，不发给模型。",
        live_room(ui),
    )
}

pub fn vision(ui: Ui) -> AnyView {
    form(
        "视觉上下文",
        "练习和直播时，每 45 秒左右截一次主屏幕，让模型概括成一句话，给观众和提词板当背景。",
        sight(ui),
    )
}

pub fn window(ui: Ui) -> AnyView {
    form(
        "窗口与快捷键",
        "直播时把提词板放在游戏旁边。",
        placement(ui),
    )
}

pub fn form(title: &str, summary: &str, content: impl IntoView) -> AnyView {
    page(
        title.to_string(),
        summary.to_string(),
        (),
        widget(
            Stack::column(0.0)
                .gap_step(SpacingRole::GroupInPage)
                .width(LengthSpec::Fill)
                .max_width(720.0),
        )
        .children(content),
    )
    .into_any()
}

fn rules(ui: Ui) -> impl IntoView {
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

fn provider(ui: Ui) -> impl IntoView {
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
            "没有模型就不能练习；直播时提词板只显示话题库原文。".to_string(),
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
                KEPT,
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

fn rhythm(ui: Ui) -> impl IntoView {
    let safety = ui.config.with_untracked(|config| config.safety.clone());
    let pace = settings_group(
        None,
        vec![
            number(
                ui,
                "每分钟最多",
                "这是上限；讲得平淡时会更少",
                "条",
                f64::from(safety.max_generated_per_minute),
                (1.0, 30.0),
                |config, value| config.safety.max_generated_per_minute = value as u8,
            ),
            number(
                ui,
                "安静多久观众可以先开口",
                "0 表示一直等你，否则最少 15 秒",
                "秒",
                f64::from(safety.silence_trigger_seconds),
                (0.0, 300.0),
                |config, value| config.safety.silence_trigger_seconds = value,
            ),
            toggle(
                "练习时也显示提词板",
                "建议先关着练临场反应",
                move || ui.settings.with(|settings| settings.prompter_in_practice),
                move |on| ui.edit_settings(move |settings| settings.prompter_in_practice = on),
            ),
        ],
    );
    let paid = settings_group(
        Some("Agent 观众可以送".into()),
        vec![
            toggle(
                "礼物",
                "",
                move || ui.config.with(|config| config.safety.channels.gift),
                move |on| ui.edit_config(move |config| config.safety.channels.gift = on),
            ),
            toggle(
                "SC",
                "",
                move || ui.config.with(|config| config.safety.channels.super_chat),
                move |on| ui.edit_config(move |config| config.safety.channels.super_chat = on),
            ),
            toggle(
                "舰长",
                "",
                move || ui.config.with(|config| config.safety.channels.membership),
                move |on| ui.edit_config(move |config| config.safety.channels.membership = on),
            ),
        ],
    );
    (pace, paid)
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

fn connection(ui: Ui) -> impl IntoView {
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
                "Echo-Live 的 WebSocket 地址",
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

fn application(ui: Ui) -> impl IntoView {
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
                "数据目录",
                "",
                path_text(move || Arc::<str>::from(ui.data_dir.get())),
            ),
            setting("版本", "", note(env!("CARGO_PKG_VERSION"))),
        ],
    )
}

fn updates(ui: Ui) -> impl IntoView {
    let playing = move || ui.session.get().is_some();
    // 有新版本时，能不能由应用自己安装。
    let found = move || {
        ui.update.with(|update| match update {
            UpdateStatus::Available(release) => Some(release.installable()),
            _ => None,
        })
    };
    let ready = move || {
        ui.update
            .with(|update| matches!(update, UpdateStatus::Ready(_)))
    };
    let busy = move || {
        ui.update.with(|update| {
            matches!(
                update,
                UpdateStatus::Checking | UpdateStatus::Downloading(_)
            )
        })
    };
    settings_group(
        Some("更新".into()),
        vec![toggle(
            "启动时检查新版本",
            "只向 GitHub 查询版本号，不会自动下载",
            move || ui.settings.with(|settings| settings.check_updates),
            move |on| ui.edit_settings(move |settings| settings.check_updates = on),
        )],
    )
    .footer(
        row_of(SpacingStep::Md).children((
            press(button("下载更新").kind(ButtonKind::Primary), ui, || {
                Msg::DownloadUpdate
            })
            .visible(move || found() == Some(true)),
            press(
                button("打开下载页").kind(ButtonKind::Primary),
                ui,
                || Msg::OpenReleasePage,
            )
            .visible(move || found() == Some(false)),
            press(
                button("退出并安装")
                    .kind(ButtonKind::Primary)
                    .disabled(playing),
                ui,
                || Msg::InstallUpdate,
            )
            .visible(ready),
            press(action("检查更新").loading(busy), ui, || {
                Msg::CheckUpdate
            })
            .visible(move || found().is_none() && !ready()),
            note(move || match ui.update.get() {
                UpdateStatus::Unknown => String::new(),
                UpdateStatus::Checking => "正在检查…".into(),
                UpdateStatus::Latest => "已经是最新版本。".into(),
                UpdateStatus::Available(release) => format!("有新版本 {}。", release.version),
                UpdateStatus::Downloading(percent) => format!("正在下载，{percent}%"),
                UpdateStatus::Ready(_) if playing() => "已经下载好，结束本场后可以安装。".into(),
                UpdateStatus::Ready(_) => "已经下载好，装完会自动重新打开。".into(),
                UpdateStatus::Failed(error) => error,
            }),
        )),
    )
}

fn sight(ui: Ui) -> impl IntoView {
    if !screen::SUPPORTED {
        return note("只支持 Windows。").into_any();
    }
    let model = ui
        .provider
        .with_untracked(|provider| provider.vision_model.clone());
    settings_group(
        None,
        vec![
            toggle(
                "定时看一眼屏幕",
                "整个主屏幕会发给模型服务，包括开着的聊天和邮件；截图不保存",
                move || ui.settings.with(|settings| settings.screen_context),
                move |on| ui.edit_settings(move |settings| settings.screen_context = on),
            ),
            setting(
                "看画面的模型",
                "需要支持图片；留空就用“模型”页里的那个",
                line_input(model, "", move |text| {
                    ui.edit_provider(|provider| provider.vision_model = text);
                }),
            ),
        ],
    )
    .footer(
        row_of(SpacingStep::Md).children((
            press(
                action("现在试一次")
                    .disabled(move || !ui.model_ready.get())
                    .loading(move || ui.glance.get() == Task::Running),
                ui,
                || Msg::TryVision,
            ),
            note(move || match (ui.glance.get(), ui.screen.get()) {
                (Task::Running, _) => "正在看…".to_string(),
                (Task::Done(summary), _) if summary.is_empty() => {
                    "模型认为画面里没有值得说的。".into()
                }
                (Task::Done(summary), _) => format!("看到：{summary}"),
                (Task::Idle, Ok(Some(summary))) => format!("刚才看到：{summary}"),
                _ => String::new(),
            }),
            callout(icons::ALERT_TRIANGLE, StatusTone::Danger, move || {
                match (ui.glance.get(), ui.screen.get()) {
                    (Task::Failed(error), _) | (Task::Idle, Err(error)) => error,
                    _ => String::new(),
                }
            })
            .quiet(),
        )),
    )
    .into_any()
}

fn secret(
    label: &'static str,
    initial: String,
    change: impl Fn(String) + Send + 'static,
) -> impl IntoView {
    widget(TextInput::new("").secure(true))
        .label(Some(Arc::from(label)))
        .model(signal(initial))
        .on(move |event: &TextChanged| change(event.value.to_string()))
        .width(Some(LengthSpec::Px(280.0)))
}

fn live_room(ui: Ui) -> impl IntoView {
    let credentials = ui.credentials.get_untracked();
    let ready = move || ui.credentials.with(|credentials| credentials.is_ready());
    let active = move || ui.bilibili.with(BilibiliStatus::active);
    let failed = move || match ui.bilibili.get() {
        BilibiliStatus::Failed(error) | BilibiliStatus::Reconnecting(error) => error,
        _ => String::new(),
    };
    settings_group(
        None,
        vec![
            setting(
                "Access Key ID",
                "在 B 站直播开放平台申请",
                line_input(credentials.access_key_id, "", move |text| {
                    ui.edit_credentials(|credentials| credentials.access_key_id = text);
                }),
            ),
            setting(
                "Access Key Secret",
                if vault::SUPPORTED {
                    "存在系统凭据库，只用来签名，不会发出去"
                } else {
                    "明文存在数据目录，只用来签名，不会发出去"
                },
                secret(
                    "Access Key Secret",
                    credentials.access_key_secret,
                    move |text| {
                        ui.edit_credentials(|credentials| credentials.access_key_secret = text);
                    },
                ),
            ),
            setting(
                "项目 ID",
                "在开放平台创建项目后得到的一串数字",
                line_input(credentials.app_id, "", move |text| {
                    ui.edit_credentials(|credentials| credentials.app_id = text);
                }),
            ),
            setting(
                "身份码",
                "决定读哪个直播间，不要告诉别人",
                secret("身份码", credentials.auth_code, move |text| {
                    ui.edit_credentials(|credentials| credentials.auth_code = text);
                }),
            ),
        ],
    )
    .footer(
        row_of(SpacingStep::Md).children((
            press(
                button("试着连接")
                    .kind(ButtonKind::Primary)
                    .disabled(move || !ready()),
                ui,
                || Msg::ConnectBilibili,
            )
            .visible(move || !active()),
            press(action("断开"), ui, || Msg::DisconnectBilibili).visible(active),
            note(move || match ui.bilibili.get() {
                BilibiliStatus::Off if ready() => "开始直播时会自动连接。".to_string(),
                BilibiliStatus::Off => "四项都填好后可以连接。".into(),
                BilibiliStatus::Connecting => "连接中…".into(),
                BilibiliStatus::Connected(name, received) => {
                    format!("已连接 {name} 的直播间，收到 {received} 条。")
                }
                BilibiliStatus::Reconnecting(_) => "断线，正在自动重连。".into(),
                BilibiliStatus::Failed(_) => String::new(),
            })
            .visible(move || !matches!(ui.bilibili.get(), BilibiliStatus::Failed(_))),
            callout(icons::ALERT_TRIANGLE, StatusTone::Danger, failed).quiet(),
        )),
    )
}

fn placement(ui: Ui) -> impl IntoView {
    let window = settings_group(
        Some("窗口".into()),
        vec![
            toggle(
                "窗口置顶",
                "盖在其他窗口上面；独占全屏的游戏仍会盖住它",
                move || ui.settings.with(|settings| settings.always_on_top),
                move |on| ui.edit_settings(move |settings| settings.always_on_top = on),
            ),
            setting(
                "窄窗",
                "提词板打开时，点直播台右上角的收起按钮",
                note("约 360 宽"),
            ),
        ],
    );
    let mut rows = vec![
        setting("换一个提词", "直播台在前面、没有在打字时", note("N")),
        setting("暂停或继续", "同上", note("P")),
        setting("离开输入框", "", note("Esc")),
    ];
    if SUPPORTED {
        rows.push(toggle(
            "全局快捷键",
            "其他窗口在前面时也响应",
            move || ui.settings.with(|settings| settings.global_hotkeys),
            move |on| ui.edit_settings(move |settings| settings.global_hotkeys = on),
        ));
        rows.extend(
            Hotkey::ALL.map(|hotkey| {
                setting(format!("全局：{}", hotkey.label()), "", note(hotkey.keys()))
            }),
        );
    } else {
        rows.push(setting("全局快捷键", "", note("只支持 Windows")));
    }
    let taken = move || {
        let taken = ui.hotkeys_taken.get();
        if taken.is_empty() {
            String::new()
        } else {
            format!("{} 被其他程序占用，没有生效。", taken.join("、"))
        }
    };
    (
        window,
        settings_group(Some("快捷键".into()), rows)
            .footer(callout(icons::ALERT_TRIANGLE, StatusTone::Warning, taken).quiet()),
    )
}
