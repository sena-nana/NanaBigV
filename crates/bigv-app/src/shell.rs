//! 应用外壳：直播台与管理界面的切换、全局提示、确认框和快捷键。

use crate::card_activation::CardActivation;
use crate::model::Msg;
use crate::navigation::Page;
use crate::pages;
use crate::ui::{Sender, Ui};
use crate::widgets::press;
use nana_ui::icons_tabler as icons;
use nana_ui::runtime::view::{
    IntoView, button, callout, column, computed, dynamic, signal, widget,
};
use nana_ui::runtime::{
    ActionDescriptor, ActionRegistry, AppContext, CONTEXT_MODAL, CONTEXT_TEXT_INPUT,
    CapturedStroke, ConfirmDialog, ConfirmIntent, ContextPredicate, DialogToggled, DocumentId,
    FrameworkError, KeyBinding, KeyContext, KeyModifiers, Keymap, KeymapState, LengthSpec,
    OverlayHost, PositionSpec, SemanticColorRole, Stack, StatusTone,
};
use nana_ui::theme::SpacingStep;
use nana_ui::{ButtonKind, RoutedInput};
use std::cell::Cell;
use std::sync::Arc;

pub fn mount(
    cx: &mut AppContext,
    document: DocumentId,
    send: Sender,
) -> Result<(Ui, Keys), FrameworkError> {
    cx.install(&CardActivation)?;
    let slot = Cell::new(None);
    cx.mount_view_root(document, || {
        let ui = Ui::new(send);
        slot.set(Some(ui));
        root(ui)
    })?;
    let ui = slot.get().ok_or(FrameworkError::InvalidInput)?;
    let keys = Keys::bind(cx, document, ui)?;
    Ok((ui, keys))
}

fn root(ui: Ui) -> impl IntoView {
    let live = computed(move || ui.page.with(|page| *page == Page::Live));
    widget(Stack::fill_column(0.0).surface(SemanticColorRole::Background)).children((
        problem_banner(ui),
        dynamic(live, move |live| {
            if *live {
                pages::live::view(ui).into_any()
            } else {
                pages::manage::view(ui).into_any()
            }
        }),
        removal_dialog(ui),
    ))
}

/// 落盘或读取问题：影响数据安全，任何页面都要看得到。
fn problem_banner(ui: Ui) -> impl IntoView {
    column()
        .visible(move || ui.problem.get().is_some())
        .children(
            widget(Stack::column(0.0).padding_step(SpacingStep::Xl, SpacingStep::Md)).children(
                callout(icons::ALERT_TRIANGLE, StatusTone::Danger, move || {
                    ui.problem.get().unwrap_or_default()
                })
                .trailing(press(
                    button("知道了").kind(ButtonKind::Text),
                    ui,
                    || Msg::DismissProblem,
                )),
            ),
        )
}

fn removal_dialog(ui: Ui) -> impl IntoView {
    let copy = move || {
        ui.removal
            .with(|removal| removal.as_ref().map(|removal| removal.copy()))
    };
    // 关闭动画期间保留最后一次的文案。
    let shown = signal(("", "", ""));
    let mut host = OverlayHost::new();
    {
        let layout = Arc::make_mut(&mut host.style.layout);
        layout.position = PositionSpec::Fixed;
        layout.offset_left = Some(LengthSpec::Px(0.0));
        layout.offset_top = Some(LengthSpec::Px(0.0));
        layout.width = Some(LengthSpec::Percent(100.0));
        layout.height = Some(LengthSpec::Percent(100.0));
    }
    widget(host).children(
        widget(ConfirmDialog::new("", "").danger(true).cancel_label("取消"))
            .bind(move |dialog| {
                if let Some(copy) = copy() {
                    shown.set_if_changed(copy);
                }
                let (title, message, confirm) = shown.get_untracked();
                dialog.title = title.into();
                dialog.message = message.into();
                dialog.confirm_label = Some(confirm.into());
            })
            .open(move || ui.removal.with(Option::is_some))
            .on(move |intent: &ConfirmIntent| {
                ui.send(match intent {
                    ConfirmIntent::Confirm { .. } => Msg::ConfirmRemoval,
                    _ => Msg::CancelRemoval,
                });
            })
            .on(move |event: &DialogToggled| {
                if !event.open {
                    ui.send(Msg::CancelRemoval);
                }
            }),
    )
}

/// 直播台快捷键。输入框获得焦点时，单键不生效。
pub struct Keys {
    ui: Ui,
    document: DocumentId,
    registry: ActionRegistry,
    keymap: Keymap,
    state: KeymapState,
}

impl Keys {
    fn bind(cx: &mut AppContext, document: DocumentId, ui: Ui) -> Result<Self, FrameworkError> {
        type Make = fn() -> Msg;
        let plain = KeyModifiers::default();
        let actions: [(&str, &str, Make); 7] = [
            ("review.adopt", "采用", || Msg::AdoptFocused),
            ("review.rewrite", "改写", || Msg::BeginRewrite),
            ("review.ignore", "忽略", || Msg::IgnoreFocused),
            ("review.next", "下一条", || Msg::FocusNext(1)),
            ("review.previous", "上一条", || Msg::FocusNext(-1)),
            ("review.cancel", "回到审核", || Msg::CancelRewrite),
            ("live.pause", "暂停或继续", || Msg::TogglePaused),
        ];
        let anywhere = ContextPredicate::always().none_of([CONTEXT_MODAL]);
        let outside_text = ContextPredicate::always().none_of([CONTEXT_MODAL, CONTEXT_TEXT_INPUT]);

        let mut registry = ActionRegistry::new();
        for (id, label, make) in actions {
            registry
                .register(ActionDescriptor::labeled(id, label).when(anywhere.clone()))
                .map_err(|_| FrameworkError::InvalidInput)?;
            cx.bind_action_handler(id, move |cx| {
                // 离开输入框，单键快捷键随即可用。
                if id == "review.cancel" {
                    cx.clear_focus(document)?;
                }
                ui.send(make());
                Ok(())
            })?;
        }
        let bindings = [
            ("review.adopt", "Enter", KeyModifiers::primary(), &anywhere),
            ("review.adopt", "a", plain, &outside_text),
            ("review.rewrite", "e", plain, &outside_text),
            ("review.ignore", "x", plain, &outside_text),
            ("review.next", "ArrowDown", plain, &outside_text),
            ("review.previous", "ArrowUp", plain, &outside_text),
            ("review.cancel", "Escape", plain, &anywhere),
            ("live.pause", "p", plain, &outside_text),
        ]
        .map(|(id, key, modifiers, when)| {
            KeyBinding::new(id, CapturedStroke::new(key, modifiers)).when(when.clone())
        });
        Ok(Self {
            ui,
            document,
            registry,
            keymap: Keymap::new(bindings),
            state: KeymapState::default(),
        })
    }

    pub fn route(&mut self, cx: &mut AppContext, input: RoutedInput<'_>) {
        if self.ui.page.get_untracked() != Page::Live {
            return;
        }
        let context = cx.document_key_context(self.document, KeyContext::new(["live"]));
        let _ = cx.dispatch_routed_key(
            &self.keymap,
            &mut self.state,
            &self.registry,
            input.event,
            input.disposition,
            &context,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Model, Removal};
    use crate::navigation::{Layer, Place};
    use bigv_core::storage::Storage;
    use nana_ui::NanaTextShaper;
    use nana_ui::runtime::LayoutViewport;
    use nana_ui::runtime::host::RuntimeDocument;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    const T0: u64 = 1_700_000_000_000;

    /// 不开窗口的完整界面：消息走真实模型，再回到真实视图。
    struct Bench {
        model: Model,
        ui: Ui,
        document: RuntimeDocument,
        shaper: NanaTextShaper,
        inbox: Receiver<Msg>,
        _dir: TempDir,
    }

    struct TempDir(std::path::PathBuf);

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Bench {
        fn new(name: &str, id: u64) -> Self {
            let dir = std::env::temp_dir().join(format!("bigv-app-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            let (outbox, inbox) = channel();
            let send: Sender = Arc::new(move |message| {
                let _ = outbox.send(message);
            });
            let id = DocumentId::new(id).unwrap();
            let mut document = RuntimeDocument::new(id);
            let (ui, _) = mount(document.context_mut(), id, send.clone()).unwrap();
            let mut bench = Self {
                model: Model::load(Storage::new(&dir), send, T0),
                ui,
                document,
                shaper: NanaTextShaper::default(),
                inbox,
                _dir: TempDir(dir),
            };
            bench.settle(T0);
            bench
        }

        fn send(&mut self, message: Msg, now: u64) {
            self.model.handle(message, now);
            self.settle(now);
        }

        /// 处理后台线程发回的一条消息。
        fn receive(&mut self, now: u64) {
            let message = self.inbox.recv_timeout(Duration::from_secs(10)).unwrap();
            self.send(message, now);
        }

        fn settle(&mut self, now: u64) {
            self.model.publish(&self.ui, now);
            for _ in 0..3 {
                self.document.context_mut().flush_reactive().unwrap();
                self.document
                    .flush(LayoutViewport::new(720.0, 600.0), &mut self.shaper)
                    .unwrap();
            }
        }
    }

    #[test]
    fn every_page_mounts_with_live_data() {
        let mut bench = Bench::new("pages", 9001);
        bench.send(Msg::Voice("这关我卡了两个小时".into()), T0);
        assert!(!bench.ui.pending.get_untracked().is_empty());
        let places = [
            Place::Plan(None),
            Place::Groups(None),
            Place::Topics(None),
            Place::Script,
            Place::Session(None),
            Place::Memory(Layer::Waiting),
            Place::Memory(Layer::Host),
            Place::Memory(Layer::Facts),
            Place::Memory(Layer::Audiences),
            Place::Memory(Layer::Recaps),
            Place::Voice,
            Place::Model,
            Place::Output,
            Place::Safety,
            Place::EchoLive,
            Place::General,
        ];
        for page in places.map(Page::Manage).into_iter().chain([Page::Live]) {
            bench.send(Msg::Open(page.clone()), T0);
            assert_eq!(bench.ui.page.get_untracked(), page);
        }
    }

    #[test]
    fn selectable_cards_respond_to_activation() {
        use nana_ui::runtime::InteractiveCard;
        let mut bench = Bench::new("cards", 9007);
        let id = DocumentId::new(9007).unwrap();
        let cx = bench.document.context_mut();
        let card = cx.create_component(id, InteractiveCard::new()).unwrap();
        assert!(cx.activate_node(card.stable_id()).unwrap());
    }

    #[test]
    fn starting_from_a_plan_switches_to_it() {
        let mut bench = Bench::new("start-plan", 9008);
        bench.ui.edit_config(|config| {
            let plan = bigv_core::config::LivePlan {
                id: "second".into(),
                ..config.current_plan().clone()
            };
            config.plans.push(plan);
        });
        bench.receive(T0);
        bench.send(Msg::Open(Page::Manage(Place::Plan(None))), T0);
        bench.send(Msg::StartWithPlan("second".into()), T0);
        assert_eq!(bench.ui.config.get_untracked().current_plan_id, "second");
        assert_eq!(bench.ui.page.get_untracked(), Page::Live);
        assert!(bench.ui.session.get_untracked().is_some());
    }

    #[test]
    fn focus_stays_put_and_moves_on_after_a_decision() {
        let mut bench = Bench::new("focus", 9002);
        bench.send(Msg::Voice("今天先聊聊那张地图".into()), T0);
        let first = bench.ui.focused.get_untracked().unwrap();

        bench.send(Msg::Voice("然后我们继续打第三关".into()), T0 + 10_000);
        assert_eq!(
            bench.ui.focused.get_untracked(),
            Some(first),
            "新候选不能抢走焦点"
        );
        assert!(bench.ui.pending.get_untracked().len() > 1);

        bench.send(Msg::BeginRewrite, T0 + 11_000);
        bench.send(Msg::AdoptFocused, T0 + 11_000);
        assert!(
            bench.ui.screen.get_untracked().is_empty(),
            "改写时快捷采用不生效"
        );
        bench.send(Msg::Rewrite("那张图我也迷路过".into()), T0 + 12_000);
        assert_eq!(
            bench.ui.screen.get_untracked()[0].content,
            "那张图我也迷路过"
        );
        assert!(!bench.ui.rewriting.get_untracked());
        assert_ne!(bench.ui.focused.get_untracked(), Some(first));
    }

    #[test]
    fn failed_model_request_falls_back_and_says_so() {
        let mut bench = Bench::new("provider", 9003);
        // 端口 9 没有服务，请求会立即失败。
        bench.send(
            Msg::EditProvider(Box::new(|provider| {
                provider.base_url = "http://127.0.0.1:9/v1".into();
                provider.api_key = "test".into();
                provider.model = "test".into();
            })),
            T0,
        );
        bench.send(Msg::Voice("听得到吗".into()), T0);
        assert!(bench.ui.generating.get_untracked());
        bench.receive(T0 + 1_000);
        assert!(!bench.ui.generating.get_untracked());
        assert!(bench.ui.model_error.get_untracked().is_some());
        assert!(
            bench
                .ui
                .pending
                .get_untracked()
                .iter()
                .all(|item| item.local)
        );
    }

    #[test]
    fn microphone_button_leads_to_the_missing_model() {
        let mut bench = Bench::new("voice", 9009);
        bench.send(Msg::StartLive, T0);
        bench.send(Msg::ToggleVoiceInput, T0);
        assert_eq!(bench.ui.page.get_untracked(), Page::Manage(Place::Voice));
        assert!(bench.ui.settings.get_untracked().voice_input);
    }

    #[test]
    fn edits_reach_disk_after_a_pause() {
        let mut bench = Bench::new("save", 9004);
        bench.send(Msg::AddFact("每周五固定联动".into()), T0);
        assert!(bench.model.needs_tick());
        bench.model.tick(T0 + 1_000);
        assert!(!bench.model.needs_tick());
        let memory = Storage::new(&bench._dir.0).load().memory;
        assert_eq!(memory.long_term_facts[0].summary, "每周五固定联动");
    }

    #[test]
    fn removal_needs_confirmation_and_keeps_the_last_plan() {
        let mut bench = Bench::new("removal", 9005);
        let topic = bench.ui.config.get_untracked().topic_cards[0].id.clone();
        let exists = |bench: &Bench| {
            let config = bench.ui.config.get_untracked();
            config.topic_cards.iter().any(|card| card.id == topic)
        };
        bench.send(Msg::AskRemoval(Removal::Topic(topic.clone())), T0);
        bench.send(Msg::CancelRemoval, T0);
        assert!(exists(&bench));
        bench.send(Msg::AskRemoval(Removal::Topic(topic.clone())), T0);
        bench.send(Msg::ConfirmRemoval, T0);
        assert!(!exists(&bench));

        let plan = bench.ui.config.get_untracked().current_plan_id;
        bench.send(Msg::AskRemoval(Removal::Plan(plan)), T0);
        bench.send(Msg::ConfirmRemoval, T0);
        assert_eq!(bench.ui.config.get_untracked().plans.len(), 1);
    }

    #[test]
    fn demo_keeps_talking_until_paused() {
        let mut bench = Bench::new("demo", 9006);
        bench.send(Msg::StartDemo, T0);
        bench.model.tick(T0);
        bench.model.tick(T0 + 20_000);
        bench.settle(T0 + 20_000);
        assert_eq!(bench.ui.turns.get_untracked().len(), 2);
        bench.send(Msg::SetPaused(true), T0 + 21_000);
        bench.model.tick(T0 + 60_000);
        bench.settle(T0 + 60_000);
        assert_eq!(bench.ui.turns.get_untracked().len(), 2);
    }
}
