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

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Compact,
    Live,
    Manage,
}

fn root(ui: Ui) -> impl IntoView {
    let shown = computed(move || {
        if ui.compact.get() {
            Shown::Compact
        } else if ui.page.with(|page| *page == Page::Live) {
            Shown::Live
        } else {
            Shown::Manage
        }
    });
    widget(Stack::fill_column(0.0).surface(SemanticColorRole::Background)).children((
        problem_banner(ui),
        dynamic(shown, move |shown| match shown {
            Shown::Compact => pages::live::compact(ui).into_any(),
            Shown::Live => pages::live::view(ui).into_any(),
            Shown::Manage => pages::manage::view(ui).into_any(),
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
        let actions: [(&str, &str, Make); 3] = [
            ("prompter.next", "换一个提词", || Msg::NextDirection),
            ("live.pause", "暂停或继续", || Msg::TogglePaused),
            ("input.leave", "离开输入框", || Msg::Open(Page::Live)),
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
                if id == "input.leave" {
                    cx.clear_focus(document)?;
                }
                ui.send(make());
                Ok(())
            })?;
        }
        let bindings = [
            ("prompter.next", "n", plain, &outside_text),
            ("live.pause", "p", plain, &outside_text),
            ("input.leave", "Escape", plain, &anywhere),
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
    use bigv_core::engine::{Mode, PracticeBlocker};
    use bigv_core::storage::Storage;
    use nana_ui::NanaTextShaper;
    use nana_ui::runtime::LayoutViewport;
    use nana_ui::runtime::host::RuntimeDocument;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    const T0: u64 = 1_700_000_000_000;

    /// 本地的模型服务：看出是哪种请求，按约定的格式回答。
    fn model_server() -> String {
        use std::io::{BufRead, BufReader, Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut size = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim().to_ascii_lowercase();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(value) = line.strip_prefix("content-length:") {
                        size = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; size];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8(body).unwrap();
                let answer = if body.contains("直播教练") {
                    r#"{"points":[{"area":"story","line":1,"quote":"把钥匙忘在桌上了","comment":"开头清楚","rewrite":"换个讲法"}],"goals":["早点说结果"]}"#
                } else if body.contains("提词员") {
                    r#"{"directions":[{"type":"extend","say":"说说后来怎么进的门"}]}"#
                } else {
                    r#"{"messages":[{"id":"v1","text":"后来进去了吗"}]}"#
                };
                let answer = format!(
                    r#"{{"model":"m","choices":[{{"message":{{"content":{answer:?}}}}}]}}"#
                );
                let mut stream = reader.into_inner();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        url
    }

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

        fn use_model(&mut self, url: String) {
            self.send(
                Msg::EditProvider(Box::new(|provider| {
                    provider.base_url = url;
                    provider.api_key = "test".into();
                    provider.model = "test".into();
                })),
                T0,
            );
        }

        fn page(&self) -> Page {
            self.ui.page.get_untracked()
        }

        fn say(&mut self, text: &str, now: u64) {
            self.send(Msg::Say(text.into()), now);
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

    const STORY: &str = "昨天出门的时候把钥匙忘在桌上了，走到楼下才想起来，物业说开锁师傅要两个小时以后才能到，我就坐在楼梯上一直等，等到天都黑了";

    #[test]
    fn a_practice_runs_from_the_first_word_to_the_analysis() {
        let mut bench = Bench::new("practice", 9001);
        bench.use_model(model_server());
        bench.send(Msg::Start(Mode::Practice), T0);
        assert!(
            bench.ui.prompting.get_untracked().is_none(),
            "默认不看提词板"
        );
        bench.say(STORY, T0 + 1_000);
        bench.receive(T0 + 3_000);
        let lines = bench.ui.lines.get_untracked();
        assert_eq!(lines[1].text, "后来进去了吗");
        bench.send(Msg::RememberAudience(lines[1].name.clone()), T0 + 4_000);
        assert_eq!(bench.ui.memory.get_untracked().audience_profiles.len(), 1);

        bench.send(Msg::End, T0 + 60_000);
        assert_eq!(bench.page(), Page::Manage(Place::Practice(Some(T0))));
        assert_eq!(bench.ui.analyses.get_untracked().len(), 1);
        bench.receive(T0 + 61_000);
        assert!(bench.ui.analyses.get_untracked().is_empty());
        let practices = bench.ui.practices.get_untracked();
        assert_eq!(
            practices[0].analysis.as_ref().unwrap().goals,
            ["早点说结果"]
        );

        // 有分析的练习也能在每一页打开，重启后还在。
        bench.model.save();
        let kept = Storage::new(&bench._dir.0).load().practices;
        assert_eq!(kept, practices);
        for page in everywhere() {
            bench.send(Msg::Open(page.clone()), T0);
            assert_eq!(bench.page(), page);
        }
        bench.send(Msg::AskRemoval(Removal::Practice(T0)), T0);
        bench.send(Msg::ConfirmRemoval, T0);
        assert!(bench.ui.practices.get_untracked().is_empty());
    }

    fn everywhere() -> Vec<Page> {
        [
            Place::Plan(None),
            Place::Groups(None),
            Place::Topics(None),
            Place::Script,
            Place::Practice(None),
            Place::Memory(Layer::Waiting),
            Place::Memory(Layer::Host),
            Place::Memory(Layer::Facts),
            Place::Memory(Layer::Audiences),
            Place::Memory(Layer::Recaps),
            Place::Voice,
            Place::Model,
            Place::Pacing,
            Place::Safety,
            Place::Bilibili,
            Place::EchoLive,
            Place::Vision,
            Place::Window,
            Place::General,
        ]
        .map(Page::Manage)
        .into_iter()
        .chain([Page::Live])
        .collect()
    }

    #[test]
    fn every_page_mounts_without_any_data_and_while_live() {
        let mut bench = Bench::new("pages", 9002);
        for page in everywhere() {
            bench.send(Msg::Open(page.clone()), T0);
            assert_eq!(bench.page(), page);
        }
        bench.send(Msg::Start(Mode::Live), T0);
        bench.say("刚开播，等等大家", T0 + 1_000);
        for page in everywhere() {
            bench.send(Msg::Open(page), T0 + 2_000);
        }
    }

    #[test]
    fn practice_waits_for_a_model() {
        let mut bench = Bench::new("no-model", 9003);
        bench.send(Msg::Start(Mode::Practice), T0);
        assert!(bench.ui.session.get_untracked().is_none());
        assert_eq!(
            bench.ui.practice_blocker.get_untracked(),
            Some(PracticeBlocker::NoModel)
        );
    }

    #[test]
    fn real_danmaku_feed_the_board() {
        use bigv_core::bilibili::BilibiliEvent;
        use bigv_core::transcript::Reaction;
        let mut bench = Bench::new("live", 9006);
        bench.use_model(model_server());
        bench.send(Msg::Start(Mode::Live), T0);
        let board = |bench: &Bench| bench.ui.prompting.get_untracked().unwrap().board;
        assert!(board(&bench).from_library);
        // 没填密钥就不连接，迟到的事件也不收。
        let reaction = |connection| Msg::Bilibili {
            connection,
            event: BilibiliEvent::Reaction(Reaction {
                name: "真实观众".into(),
                text: "钥匙找到没".into(),
                ..Reaction::default()
            }),
        };
        bench.send(reaction(0), T0);
        assert!(bench.ui.lines.get_untracked().is_empty());

        // 项目 ID 不是数字，连接在发请求之前就会停下。
        bench.send(
            Msg::EditCredentials(Box::new(|credentials| {
                credentials.app_id = "不是数字".into();
            })),
            T0,
        );
        bench.send(Msg::ConnectBilibili, T0);
        bench.send(reaction(1), T0 + 1_000);
        assert_eq!(bench.ui.lines.get_untracked().len(), 1);
        while board(&bench).from_library {
            bench.receive(T0 + 2_000);
        }
        assert_eq!(board(&bench).directions[0].say, "说说后来怎么进的门");
        if bench.ui.bilibili.get_untracked().active() {
            bench.receive(T0 + 3_000);
        }
        assert!(matches!(
            bench.ui.bilibili.get_untracked(),
            crate::ui::BilibiliStatus::Failed(_)
        ));

        bench.send(Msg::SetCompact(true), T0 + 4_000);
        assert!(bench.ui.compact.get_untracked());
        bench.send(Msg::NextDirection, T0 + 5_000);
        assert!(bench.ui.prompting.get_untracked().unwrap().busy);
        bench.send(Msg::End, T0 + 60_000);
        assert!(!bench.ui.compact.get_untracked(), "结束后恢复正常窗口");
        assert_eq!(bench.page(), Page::Live);
        assert_eq!(bench.ui.memory.get_untracked().session_recaps.len(), 1);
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
        bench.send(Msg::StartWithPlan(Mode::Live, "second".into()), T0);
        assert_eq!(bench.ui.config.get_untracked().current_plan_id, "second");
        assert_eq!(bench.ui.page.get_untracked(), Page::Live);
        assert!(bench.ui.session.get_untracked().is_some());
    }

    #[test]
    fn a_failed_model_is_reported_and_nobody_pretends_to_answer() {
        let mut bench = Bench::new("provider", 9010);
        // 端口 9 没有服务，请求会立即失败。
        bench.use_model("http://127.0.0.1:9/v1".into());
        bench.send(Msg::Start(Mode::Practice), T0);
        bench.say("听得到吗", T0);
        bench.receive(T0 + 1_000);
        assert!(bench.ui.audience_error.get_untracked().is_some());
        assert_eq!(bench.ui.lines.get_untracked().len(), 1);
    }

    #[test]
    fn microphone_button_leads_to_the_missing_model() {
        let mut bench = Bench::new("voice", 9009);
        bench.send(Msg::Start(Mode::Live), T0);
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
}
