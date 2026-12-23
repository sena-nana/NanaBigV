//! 准备：方案、话题卡、观众组和梗库。左边列表，右边编辑当前选中项。

use crate::model::{Msg, Removal};
use crate::shell::page_heading;
use crate::ui::Ui;
use crate::widgets::{
    action, choices, line_input, lines, note, paragraph, percent, press, row_of, scroll, setting,
    styled, tall, toggle,
};
use bigv_core::config::{
    AudienceGroup, LiveAssistConfig, LivePlan, MemoryScope, TopicCard, TopicStage, new_group,
    new_topic,
};
use nana_ui::ButtonKind;
use nana_ui::runtime::view::{
    EachExt, IntoView, Signal, button, computed, dynamic, list_item, settings_group, signal, widget,
};
use nana_ui::runtime::{LengthSpec, SemanticColorRole, Stack, Text};
use nana_ui::theme::{SpacingRole, SpacingStep, TextWeight, TypeRole};

const LIST_WIDTH: f32 = 220.0;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Plans,
    Topics,
    Groups,
    Memes,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Plans, "方案"),
    (Tab::Topics, "话题卡"),
    (Tab::Groups, "观众组"),
    (Tab::Memes, "梗库"),
];

pub fn view(ui: Ui) -> impl IntoView {
    let tab = signal(Tab::Plans);
    widget(
        Stack::fill_column(0.0)
            .gap_step(SpacingStep::Xl)
            .padding(20.0),
    )
    .children((
        page_heading(
            "准备",
            choices(&TABS, move || tab.get(), move |next| tab.set(next)),
        ),
        dynamic(tab, move |tab| match tab {
            Tab::Plans => catalog(ui, PLANS).into_any(),
            Tab::Topics => catalog(ui, TOPICS).into_any(),
            Tab::Groups => catalog(ui, GROUPS).into_any(),
            Tab::Memes => scroll(memes(ui)).into_any(),
        }),
    ))
}

/// 一类可增删的条目。
#[derive(Clone, Copy)]
struct Catalog {
    add_label: &'static str,
    empty: &'static str,
    /// (id, 名称, 列表右侧说明)
    entries: fn(&LiveAssistConfig) -> Vec<(String, String, &'static str)>,
    add: fn(&mut LiveAssistConfig, String),
    editor: fn(Ui, &str) -> nana_ui::runtime::view::AnyView,
    prefix: &'static str,
}

const PLANS: Catalog = Catalog {
    add_label: "新建方案",
    empty: "",
    entries: |config| {
        let entry = |plan: &LivePlan| {
            let mark = if plan.id == config.current_plan_id {
                "使用中"
            } else {
                ""
            };
            (plan.id.clone(), plan.title.clone(), mark)
        };
        config.plans.iter().map(entry).collect()
    },
    add: |config, id| {
        // 以当前方案为底，省得重新勾选。
        let plan = LivePlan {
            id,
            title: "新方案".into(),
            ..config.current_plan().clone()
        };
        config.plans.push(plan);
    },
    editor: plan_editor,
    prefix: "plan",
};

const TOPICS: Catalog = Catalog {
    add_label: "新建话题卡",
    empty: "还没有话题卡。话题卡给主播提词，也让弹幕围绕它提问。",
    entries: |config| {
        let entry =
            |topic: &TopicCard| (topic.id.clone(), topic.title.clone(), topic.stage.label());
        config.topic_cards.iter().map(entry).collect()
    },
    add: |config, id| {
        config.topic_cards.push(new_topic(id.clone()));
        select_in_current_plan(config, |plan| plan.topic_card_ids.push(id));
    },
    editor: topic_editor,
    prefix: "topic",
};

const GROUPS: Catalog = Catalog {
    add_label: "新建观众组",
    empty: "",
    entries: |config| {
        let entry = |group: &AudienceGroup| (group.id.clone(), group.name.clone(), "");
        config.audience_groups.iter().map(entry).collect()
    },
    add: |config, id| {
        config.audience_groups.push(new_group(id.clone()));
        select_in_current_plan(config, |plan| plan.audience_group_ids.push(id));
    },
    editor: group_editor,
    prefix: "group",
};

fn select_in_current_plan(config: &mut LiveAssistConfig, edit: impl FnOnce(&mut LivePlan)) {
    let id = config.current_plan_id.clone();
    edit_plan(config, &id, edit);
}

fn catalog(ui: Ui, catalog: Catalog) -> impl IntoView {
    let entries = computed(move || ui.config.with(catalog.entries));
    let initial = ui.config.with_untracked(|config| {
        let entries = (catalog.entries)(config);
        let current = entries.iter().find(|(_, _, mark)| *mark == "使用中");
        current.or(entries.first()).map(|(id, _, _)| id.clone())
    });
    let chosen: Signal<Option<String>> = signal(initial);
    // 选中项被删除后回到第一项。
    let selected = computed(move || {
        let id = chosen.get();
        entries.with(|entries| {
            let exists = entries
                .iter()
                .any(|(entry, _, _)| Some(entry) == id.as_ref());
            if exists {
                id
            } else {
                entries.first().map(|(id, _, _)| id.clone())
            }
        })
    });
    let add = move || {
        let id = format!("{}-{}", catalog.prefix, bigv_core::clock::now_ms());
        chosen.set(Some(id.clone()));
        ui.edit_config(move |config| (catalog.add)(config, id));
    };
    widget(
        Stack::fill_row(0.0)
            .gap_step(SpacingStep::Xxxl)
            .min_height(LengthSpec::Px(0.0)),
    )
    .children((
        widget(
            Stack::column(0.0)
                .gap_step(SpacingStep::Md)
                .width(LengthSpec::Px(LIST_WIDTH))
                .height(LengthSpec::Fill)
                .shrink(0.0),
        )
        .children((
            action(catalog.add_label).on_activate(add),
            scroll(
                entries
                    .each(
                        |entry| entry.clone(),
                        move |(id, name, mark)| {
                            let target = id.clone();
                            list_item(if name.trim().is_empty() {
                                "未命名".into()
                            } else {
                                name
                            })
                            .detail(mark.to_string())
                            .selected(move || selected.get().as_ref() == Some(&id))
                            .on_activate(move || chosen.set(Some(target.clone())))
                        },
                    )
                    .gap(2.0),
            ),
        )),
        dynamic(selected, move |id| match id {
            Some(id) => scroll((catalog.editor)(ui, id)).into_any(),
            None => note(catalog.empty).into_any(),
        }),
    ))
}

fn form() -> nana_ui::runtime::view::El<Stack> {
    widget(
        Stack::column(0.0)
            .gap_step(SpacingRole::GroupInPage)
            .width(LengthSpec::Fill)
            .max_width(720.0)
            .with_layout(|layout| layout.padding_bottom = Some(LengthSpec::Px(24.0))),
    )
}

fn title_row(name: impl Fn() -> String + Send + 'static, tools: impl IntoView) -> impl IntoView {
    row_of(SpacingStep::Sm).children((
        styled(
            name,
            TypeRole::CardTitle,
            TextWeight::Bold,
            SemanticColorRole::Text,
        )
        .bind(|text: &mut Text| *text = text.clone().truncating()),
        widget(Stack::spacer()),
        tools,
    ))
}

// ---- 方案 ----

fn edit_plan(config: &mut LiveAssistConfig, id: &str, edit: impl FnOnce(&mut LivePlan)) {
    if let Some(plan) = config.plans.iter_mut().find(|plan| plan.id == id) {
        edit(plan);
    }
}

fn set_member(ids: &mut Vec<String>, id: &str, member: bool) {
    ids.retain(|entry| entry != id);
    if member {
        ids.push(id.to_string());
    }
}

fn plan_editor(ui: Ui, id: &str) -> nana_ui::runtime::view::AnyView {
    let id = id.to_string();
    let config = ui.config.get_untracked();
    let Some(plan) = config.plans.iter().find(|plan| plan.id == id).cloned() else {
        return ().into_any();
    };
    // 把一次编辑绑定到这份方案。
    let edit = {
        let id = id.clone();
        move |change: Box<dyn FnOnce(&mut LivePlan) + Send>| {
            let id = id.clone();
            ui.edit_config(move |config| edit_plan(config, &id, change));
        }
    };
    macro_rules! set {
        ($field:ident) => {{
            let edit = edit.clone();
            move |value| edit(Box::new(move |plan| plan.$field = value))
        }};
    }
    let current = {
        let id = id.clone();
        move || ui.config.with(|config| config.current_plan_id == id)
    };
    let idle = {
        let current = current.clone();
        move || !current()
    };
    let name = {
        let id = id.clone();
        move || {
            ui.config.with(|config| {
                let plan = config.plans.iter().find(|plan| plan.id == id);
                plan.map(|plan| plan.title.clone()).unwrap_or_default()
            })
        }
    };

    let member = |list: fn(&LivePlan) -> &Vec<String>, entry: &str| {
        let (id, entry) = (id.clone(), entry.to_string());
        move || {
            ui.config.with(|config| {
                let plan = config.plans.iter().find(|plan| plan.id == id);
                plan.is_some_and(|plan| list(plan).contains(&entry))
            })
        }
    };
    let groups = config
        .audience_groups
        .iter()
        .map(|group| {
            let (edit, entry) = (edit.clone(), group.id.clone());
            toggle(
                group.name.clone(),
                group.use_case.clone(),
                member(|plan| &plan.audience_group_ids, &group.id),
                move |on| {
                    let entry = entry.clone();
                    edit(Box::new(move |plan| {
                        set_member(&mut plan.audience_group_ids, &entry, on);
                    }));
                },
            )
        })
        .collect();
    let topics: Vec<_> = config
        .topic_cards
        .iter()
        .map(|topic| {
            let (edit, entry) = (edit.clone(), topic.id.clone());
            toggle(
                topic.title.clone(),
                topic.stage.label(),
                member(|plan| &plan.topic_card_ids, &topic.id),
                move |on| {
                    let entry = entry.clone();
                    edit(Box::new(move |plan| {
                        set_member(&mut plan.topic_card_ids, &entry, on);
                    }));
                },
            )
        })
        .collect();

    let outline = config.outline.clone();
    let (use_id, remove_id) = (id.clone(), id.clone());
    form()
        .children((
            title_row(
                name,
                (
                    button("使用此方案")
                        .kind(ButtonKind::Primary)
                        .on_activate(move || {
                            let id = use_id.clone();
                            ui.edit_config(move |config| config.current_plan_id = id);
                        })
                        .visible(idle),
                    press(action("删除"), ui, move || {
                        Msg::AskRemoval(Removal::Plan(remove_id.clone()))
                    })
                    .visible(move || ui.config.with(|config| config.plans.len() > 1)),
                ),
            ),
            settings_group(
                Some("本场信息".into()),
                vec![
                    setting(
                        "方案名称",
                        "",
                        line_input(plan.title, "例如：周五杂谈", set!(title)),
                    ),
                    setting(
                        "直播类型",
                        "",
                        line_input(plan.stream_type, "杂谈、游戏、绘画…", set!(stream_type)),
                    ),
                    setting(
                        "今天的主题",
                        "",
                        line_input(plan.theme, "例如：解谜游戏通关", set!(theme)),
                    ),
                    setting(
                        "主播状态",
                        "弹幕会照顾到它",
                        line_input(plan.host_state, "例如：嗓子不舒服，少笑", set!(host_state)),
                    ),
                    tall(
                        "希望聊到",
                        "每行一个",
                        lines(&plan.focus_topics, "", set!(focus_topics)),
                    ),
                    tall(
                        "不要提到",
                        "每行一个词。生成结果只要包含这些词就会被拦截",
                        lines(&plan.banned_topics, "", set!(banned_topics)),
                    ),
                ],
            ),
            settings_group(Some("参与的观众组".into()), groups),
            (!topics.is_empty()).then(|| settings_group(Some("使用的话题卡".into()), topics)),
            settings_group(
                Some("直播大纲（所有方案共用）".into()),
                vec![
                    tall(
                        "开场",
                        "",
                        paragraph(outline.opening, "", move |text| {
                            ui.edit_config(|config| config.outline.opening = text);
                        }),
                    ),
                    tall(
                        "主要内容",
                        "",
                        paragraph(outline.main_content, "", move |text| {
                            ui.edit_config(|config| config.outline.main_content = text);
                        }),
                    ),
                    tall(
                        "互动点",
                        "每行一个",
                        lines(&outline.interaction_points, "", move |items| {
                            ui.edit_config(|config| config.outline.interaction_points = items);
                        }),
                    ),
                    tall(
                        "收尾",
                        "",
                        paragraph(outline.closing, "", move |text| {
                            ui.edit_config(|config| config.outline.closing = text);
                        }),
                    ),
                    tall(
                        "禁止跑偏",
                        "每行一个词，命中即拦截",
                        lines(&outline.forbidden_detours, "", move |items| {
                            ui.edit_config(|config| config.outline.forbidden_detours = items);
                        }),
                    ),
                ],
            ),
        ))
        .into_any()
}

// ---- 话题卡 ----

fn topic_editor(ui: Ui, id: &str) -> nana_ui::runtime::view::AnyView {
    let id = id.to_string();
    let find = {
        let id = id.clone();
        move |config: &LiveAssistConfig| {
            config
                .topic_cards
                .iter()
                .find(|topic| topic.id == id)
                .cloned()
        }
    };
    let Some(topic) = ui.config.with_untracked(&find) else {
        return ().into_any();
    };
    let edit = {
        let id = id.clone();
        move |change: Box<dyn FnOnce(&mut TopicCard) + Send>| {
            let id = id.clone();
            ui.edit_config(move |config| {
                if let Some(topic) = config.topic_cards.iter_mut().find(|topic| topic.id == id) {
                    change(topic);
                }
            });
        }
    };
    macro_rules! set {
        ($field:ident) => {{
            let edit = edit.clone();
            move |value| edit(Box::new(move |topic| topic.$field = value))
        }};
    }
    let (name, stage) = (find.clone(), find);
    form()
        .children((
            title_row(
                move || {
                    ui.config
                        .with(|config| name(config).map(|topic| topic.title))
                        .unwrap_or_default()
                },
                press(action("删除"), ui, move || {
                    Msg::AskRemoval(Removal::Topic(id.clone()))
                }),
            ),
            settings_group(
                None,
                vec![
                    setting(
                        "话题",
                        "",
                        line_input(topic.title, "例如：最近的小事", set!(title)),
                    ),
                    setting(
                        "适合阶段",
                        "",
                        choices(
                            &TopicStage::ALL.map(|stage| (stage, stage.label())),
                            move || {
                                ui.config
                                    .with(|config| stage(config).map(|topic| topic.stage))
                                    .unwrap_or(TopicStage::Middle)
                            },
                            set!(stage),
                        ),
                    ),
                    tall(
                        "主播提词",
                        "直播时显示在右上角",
                        paragraph(topic.host_talking_point, "", set!(host_talking_point)),
                    ),
                    tall(
                        "参考弹幕",
                        "每行一条。模型参考它的问法，本地模板直接使用",
                        lines(&topic.recommended_danmaku, "", set!(recommended_danmaku)),
                    ),
                    tall(
                        "不宜内容",
                        "每行一个词，命中即拦截",
                        lines(&topic.unsuitable_content, "", set!(unsuitable_content)),
                    ),
                ],
            ),
        ))
        .into_any()
}

// ---- 观众组 ----

fn group_editor(ui: Ui, id: &str) -> nana_ui::runtime::view::AnyView {
    let id = id.to_string();
    let find = {
        let id = id.clone();
        move |config: &LiveAssistConfig| {
            config
                .audience_groups
                .iter()
                .find(|group| group.id == id)
                .cloned()
        }
    };
    let Some(group) = ui.config.with_untracked(&find) else {
        return ().into_any();
    };
    let edit = {
        let id = id.clone();
        move |change: Box<dyn FnOnce(&mut AudienceGroup) + Send>| {
            let id = id.clone();
            ui.edit_config(move |config| {
                if let Some(group) = config
                    .audience_groups
                    .iter_mut()
                    .find(|group| group.id == id)
                {
                    change(group);
                }
            });
        }
    };
    macro_rules! set {
        ($field:ident) => {{
            let edit = edit.clone();
            move |value| edit(Box::new(move |group| group.$field = value))
        }};
    }
    let (name, scope) = (find.clone(), find);
    let advanced = {
        let edit = edit.clone();
        move |text: String| {
            edit(Box::new(move |group| {
                group.advanced_prompt = (!text.trim().is_empty()).then_some(text);
            }));
        }
    };
    form()
        .children((
            title_row(
                move || {
                    ui.config
                        .with(|config| name(config).map(|group| group.name))
                        .unwrap_or_default()
                },
                press(action("删除"), ui, move || {
                    Msg::AskRemoval(Removal::Group(id.clone()))
                })
                .visible(move || ui.config.with(|config| config.audience_groups.len() > 1)),
            ),
            settings_group(
                Some("是谁".into()),
                vec![
                    setting(
                        "名称",
                        "",
                        line_input(group.name, "例如：路人组", set!(name)),
                    ),
                    tall(
                        "作用",
                        "写给模型看的背景",
                        paragraph(group.use_case, "", set!(use_case)),
                    ),
                    setting(
                        "知道什么",
                        "决定模型能用哪些记忆",
                        choices(
                            &MemoryScope::ALL.map(|scope| (scope, scope.label())),
                            move || {
                                ui.config
                                    .with(|config| scope(config).map(|group| group.memory_scope))
                                    .unwrap_or(MemoryScope::CurrentSessionOnly)
                            },
                            set!(memory_scope),
                        ),
                    ),
                ],
            ),
            settings_group(
                Some("怎么说话".into()),
                vec![
                    setting(
                        "句子长度",
                        "",
                        line_input(group.average_length, "短句、普通…", set!(average_length)),
                    ),
                    tall(
                        "语气",
                        "每行一个",
                        lines(&group.language_styles, "", set!(language_styles)),
                    ),
                    tall(
                        "边界",
                        "每行一条，例如：不剧透",
                        lines(&group.boundary_rules, "", set!(boundary_rules)),
                    ),
                    tall(
                        "补充要求",
                        "只对这个组生效",
                        paragraph(group.advanced_prompt.unwrap_or_default(), "", advanced),
                    ),
                ],
            ),
            settings_group(
                Some("说什么、多久说一次".into()),
                vec![
                    percent(
                        "活跃度",
                        "被选中发言的机会",
                        group.frequency,
                        set!(frequency),
                    ),
                    percent(
                        "冷场时活跃度",
                        "",
                        group.silence_trigger_rate,
                        set!(silence_trigger_rate),
                    ),
                    percent("提问", "", group.question_rate, set!(question_rate)),
                    percent("捧场", "", group.praise_rate, set!(praise_rate)),
                    percent("接梗", "", group.meme_rate, set!(meme_rate)),
                    percent("轻吐槽", "", group.roast_rate, set!(roast_rate)),
                    percent("围绕话题卡", "", group.topic_rate, set!(topic_rate)),
                ],
            ),
        ))
        .into_any()
}

// ---- 梗库 ----

fn memes(ui: Ui) -> impl IntoView {
    let library = ui
        .config
        .with_untracked(|config| config.meme_library.clone());
    form().children((
        note("只有“知道什么”选了“熟悉房间梗”的观众组会用到。所有方案共用。"),
        settings_group(
            None,
            vec![
                tall(
                    "房间梗",
                    "每行一个",
                    lines(&library.room_memes, "", move |items| {
                        ui.edit_config(|config| config.meme_library.room_memes = items);
                    }),
                ),
                tall(
                    "主播口头禅",
                    "每行一个",
                    lines(&library.catchphrases, "", move |items| {
                        ui.edit_config(|config| config.meme_library.catchphrases = items);
                    }),
                ),
                tall(
                    "粉丝称呼",
                    "每行一个",
                    lines(&library.fan_names, "", move |items| {
                        ui.edit_config(|config| config.meme_library.fan_names = items);
                    }),
                ),
                tall(
                    "停用的梗",
                    "每行一个，命中即拦截",
                    lines(&library.disabled_memes, "", move |items| {
                        ui.edit_config(|config| config.meme_library.disabled_memes = items);
                    }),
                ),
            ],
        ),
    ))
}
