//! 观众组：谁在说话、怎么说、多久说一次。所有方案共用。

use super::{form, title_row};
use crate::model::{Msg, Removal};
use crate::ui::Ui;
use crate::widgets::{
    action, choices, line_input, lines, paragraph, percent, press, setting, tall, words,
};
use bigv_core::config::{AudienceGroup, LiveAssistConfig, MemoryScope};
use nana_ui::runtime::view::{AnyView, IntoView, settings_group};

pub fn editor(ui: Ui, id: &str) -> AnyView {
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
                        "",
                        words(
                            &group.language_styles,
                            "例如：口语、短促，回车添加",
                            set!(language_styles),
                        ),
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
