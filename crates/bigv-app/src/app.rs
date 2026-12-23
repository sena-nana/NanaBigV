//! 与 NanaUI 宿主的接口：窗口、键盘、定时唤醒和主题。

use crate::model::{Model, Msg};
use crate::shell::{self, Keys};
use crate::ui::{Sender, Ui};
use bigv_core::clock::now_ms;
use bigv_core::config::Appearance;
use bigv_core::storage::Storage;
use nana_ui::runtime::{CompiledTheme, FrameworkError};
use nana_ui::theme::{ThemeAppearance, builtin_theme_arc};
use nana_ui::{
    ApplicationState, ApplicationWindow, NanaApplication, RoutedInput, RuntimeProgramContext,
    RuntimeProgramUpdate,
};
use nana_ui_platform::WindowId;
use nana_ui_platform::host::WindowCommand;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(500);

pub struct App {
    model: Model,
    view: Option<(Ui, Keys)>,
    wake_at: Option<Instant>,
}

impl App {
    fn refresh(
        &mut self,
        windows: &mut HashMap<WindowId, ApplicationWindow>,
        id: WindowId,
    ) -> RuntimeProgramUpdate {
        self.schedule();
        let (Some(window), Some((ui, _))) = (windows.get_mut(&id), &self.view) else {
            return RuntimeProgramUpdate::default();
        };
        self.model.publish(ui, now_ms());
        if let Err(error) = window.document.context_mut().flush_reactive() {
            eprintln!("界面更新失败：{error}");
        }
        RuntimeProgramUpdate::redraw(id)
    }

    fn schedule(&mut self) {
        self.wake_at = if self.model.needs_tick() {
            self.wake_at.or_else(|| Some(Instant::now() + TICK))
        } else {
            None
        };
    }
}

impl ApplicationState for App {
    type Message = Msg;
    type Error = String;

    fn initialize(context: &RuntimeProgramContext<Msg>) -> Result<Self, String> {
        let paths = NanaApplication::paths().ok_or("无法确定数据目录")?;
        let context = context.clone();
        let send: Sender = Arc::new(move |message| context.dispatch(message));
        Ok(Self {
            model: Model::load(Storage::new(paths.data()), send, now_ms()),
            view: None,
            wake_at: None,
        })
    }

    fn build(
        &mut self,
        window: &mut ApplicationWindow,
        context: &RuntimeProgramContext<Msg>,
    ) -> Result<(), String> {
        let context = context.clone();
        let send: Sender = Arc::new(move |message| context.dispatch(message));
        let document = window.document.document();
        let cx = window.document.context_mut();
        let view = shell::mount(cx, document, send).map_err(|error| error.to_string())?;
        self.model.publish(&view.0, now_ms());
        cx.flush_reactive().map_err(|error| error.to_string())?;
        self.view = Some(view);
        self.schedule();
        Ok(())
    }

    fn update(
        &mut self,
        message: Msg,
        windows: &mut HashMap<WindowId, ApplicationWindow>,
        context: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        self.model.handle(message, now_ms());
        self.refresh(windows, context.window_id())
    }

    fn input_event(
        &mut self,
        id: WindowId,
        input: RoutedInput<'_>,
        windows: &mut HashMap<WindowId, ApplicationWindow>,
        _: &RuntimeProgramContext<Msg>,
    ) -> Result<RuntimeProgramUpdate, FrameworkError> {
        if let (Some(window), Some((_, keys))) = (windows.get_mut(&id), &mut self.view) {
            keys.route(window.document.context_mut(), input);
        }
        Ok(RuntimeProgramUpdate::default())
    }

    fn next_wakeup(&self) -> Option<Instant> {
        self.wake_at
    }

    fn wake(
        &mut self,
        _: Instant,
        windows: &mut HashMap<WindowId, ApplicationWindow>,
        context: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        self.wake_at = None;
        self.model.tick(now_ms());
        self.refresh(windows, context.window_id())
    }

    fn close_requested(
        &mut self,
        id: WindowId,
        _: &mut HashMap<WindowId, ApplicationWindow>,
        _: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        self.model.shut_down();
        RuntimeProgramUpdate {
            window_commands: vec![WindowCommand::Close(id)],
            ..RuntimeProgramUpdate::default()
        }
    }

    fn theme(&self) -> Arc<CompiledTheme> {
        builtin_theme_arc(match self.model.settings().appearance {
            Appearance::Dark => ThemeAppearance::Dark,
            Appearance::Light => ThemeAppearance::Light,
        })
    }
}
