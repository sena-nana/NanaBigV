//! 话题库里的一个话题：怎么开头、怎么讲、怎么把观众带进来。所有方案共用。

use super::{form, title_row};
use crate::model::{Msg, Removal};
use crate::ui::Ui;
use crate::widgets::{action, choices, line_input, lines, paragraph, press, setting, tall, words};
use bigv_core::config::{LiveAssistConfig, TopicCard, TopicStage};
use nana_ui::runtime::view::{AnyView, IntoView, settings_group};

pub fn editor(ui: Ui, id: &str) -> AnyView {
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
                        "怎么开头",
                        "能直接说出口的一两句；没有模型时提词板原样显示",
                        paragraph(topic.host_talking_point, "", set!(host_talking_point)),
                    ),
                    tall(
                        "故事要点",
                        "每行一条，按讲的顺序",
                        lines(&topic.story_points, "", set!(story_points)),
                    ),
                    tall(
                        "抛给观众的问题",
                        "每行一条",
                        lines(&topic.questions, "", set!(questions)),
                    ),
                    tall(
                        "适合从哪里转过来",
                        "例如：聊到吃的、有人问近况",
                        words(&topic.leads, "回车添加", set!(leads)),
                    ),
                    tall(
                        "观众可能会问",
                        "每行一条，提词板用来判断什么时候该转到这里",
                        lines(&topic.recommended_danmaku, "", set!(recommended_danmaku)),
                    ),
                    tall(
                        "不宜内容",
                        "命中即拦截",
                        words(
                            &topic.unsuitable_content,
                            "回车添加",
                            set!(unsuitable_content),
                        ),
                    ),
                ],
            ),
        ))
        .into_any()
}
