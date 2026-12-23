//! 复盘：左边选场次或一层长期记忆，右边查看。

mod memory;
mod sessions;

use crate::ui::Ui;
use crate::widgets::{note, page, rail_group, rail_row, with_rail};
use memory::Layer;
use nana_ui::runtime::Stack;
use nana_ui::runtime::view::{
    EachExt, IntoView, WhenExt, column, computed, dynamic, signal, widget,
};

#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    /// 场次的开播时间；`None` 表示最近一场。
    Session(Option<u64>),
    Memory(Layer),
}

pub fn view(ui: Ui) -> impl IntoView {
    let place = signal(Place::Session(None));
    let sessions = computed(move || ui.records.with(|records| sessions::summarize(records)));
    let shown = computed(move || match place.get() {
        // 记录清空或被挤掉后回到最近一场。
        Place::Session(id) => Place::Session(sessions.with(|sessions| {
            id.filter(|id| sessions.iter().any(|session| session.id == *id))
                .or_else(|| sessions.first().map(|session| session.id))
        })),
        place => place,
    });
    let layers: Vec<_> = Layer::ALL
        .into_iter()
        .map(|layer| {
            rail_row(
                layer.label().to_string(),
                move || match layer.count(ui) {
                    0 => String::new(),
                    count => count.to_string(),
                },
                move || shown.get() == Place::Memory(layer),
                move || place.set(Place::Memory(layer)),
            )
        })
        .collect();
    with_rail(
        (
            rail_group(
                "场次",
                (),
                (
                    (move || sessions.with(Vec::is_empty)).then_show(|| {
                        widget(Stack::column(0.0).padding_xy(8.0, 4.0))
                            .children(note("还没有互动记录"))
                    }),
                    sessions
                        .each(
                            |session| (session.id, session.name.clone()),
                            move |session| {
                                let id = session.id;
                                rail_row(
                                    session.name,
                                    move || {
                                        sessions.with(|sessions| {
                                            let session =
                                                sessions.iter().find(|session| session.id == id);
                                            session
                                                .map(|session| format!("{} 条", session.total))
                                                .unwrap_or_default()
                                        })
                                    },
                                    move || shown.get() == Place::Session(Some(id)),
                                    move || place.set(Place::Session(Some(id))),
                                )
                            },
                        )
                        .gap(2.0),
                ),
            ),
            rail_group("长期记忆", (), column().gap(2.0).children(layers)),
        ),
        dynamic(shown, move |shown| match shown {
            Place::Session(id) => page(sessions::view(ui, *id)).into_any(),
            Place::Memory(layer) => page(memory::view(ui, *layer)).into_any(),
        }),
    )
}
