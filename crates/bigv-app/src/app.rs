//! 与 NanaUI 宿主的接口：窗口、键盘、定时唤醒和主题。

use crate::model::{Model, Msg};
use crate::shell::{self, Keys};
use crate::theme;
use crate::ui::{Sender, Ui};
use bigv_core::clock::now_ms;
use bigv_core::config::Appearance;
use bigv_core::storage::Storage;
use bigv_core::vault;
use nana_ui::runtime::{CompiledTheme, FrameworkError};
use nana_ui::{
    ApplicationState, ApplicationWindow, NanaApplication, RoutedInput, RuntimeProgramContext,
    RuntimeProgramUpdate,
};
use nana_ui_platform::host::WindowCommand;
use nana_ui_platform::{WindowEvent, WindowGeometry, WindowId};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(500);
/// 正常窗口的最小尺寸，也用于 `main` 里的初始设置。
pub const MINIMUM: (f64, f64) = (720.0, 600.0);
/// 只有提词板的窄窗。
const COMPACT: (f64, f64) = (360.0, 420.0);
const COMPACT_MINIMUM: (f64, f64) = (320.0, 240.0);

pub struct App {
    model: Model,
    view: Option<(Ui, Keys)>,
    wake_at: Option<Instant>,
    /// 已经应用到窗口的状态：(置顶, 窄窗)。
    window: (bool, bool),
    /// 正常窗口最近的位置和大小，退出窄窗时恢复。
    normal: Option<WindowGeometry>,
}

impl App {
    fn refresh(
        &mut self,
        windows: &mut HashMap<WindowId, ApplicationWindow>,
        id: WindowId,
    ) -> RuntimeProgramUpdate {
        if self.model.quitting() {
            return self.quit(id);
        }
        self.schedule();
        let (Some(window), Some((ui, _))) = (windows.get_mut(&id), &self.view) else {
            return RuntimeProgramUpdate::default();
        };
        self.model.publish(ui, now_ms());
        if let Err(error) = window.document.context_mut().flush_reactive() {
            eprintln!("界面更新失败：{error}");
        }
        RuntimeProgramUpdate {
            window_commands: self.window_commands(id),
            ..RuntimeProgramUpdate::redraw(id)
        }
    }

    fn quit(&mut self, id: WindowId) -> RuntimeProgramUpdate {
        self.model.shut_down();
        RuntimeProgramUpdate {
            window_commands: vec![WindowCommand::Close(id)],
            ..RuntimeProgramUpdate::default()
        }
    }

    /// 让窗口与设置一致需要的命令。
    fn window_commands(&mut self, id: WindowId) -> Vec<WindowCommand> {
        let wanted = (self.model.settings().always_on_top, self.model.compact());
        let current = std::mem::replace(&mut self.window, wanted);
        let mut commands = Vec::new();
        if wanted.0 != current.0 {
            commands.push(WindowCommand::SetAlwaysOnTop {
                id,
                always_on_top: wanted.0,
            });
        }
        let limits = |minimum, maximum| WindowCommand::SetSizeLimits {
            id,
            minimum: Some(minimum),
            maximum,
        };
        match (current.1, wanted.1) {
            (false, true) => commands.extend([
                WindowCommand::SetMaximized {
                    id,
                    maximized: false,
                },
                // 先用上限把窗口收窄，再放开，之后可以自由拖动大小。
                limits(COMPACT_MINIMUM, Some(COMPACT)),
                limits(COMPACT_MINIMUM, None),
            ]),
            (true, false) => {
                commands.push(limits(MINIMUM, None));
                if let Some(geometry) = &self.normal {
                    if let Some(position) = geometry.logical_position {
                        commands.push(WindowCommand::SetBounds {
                            id,
                            position,
                            size: geometry.logical_size,
                        });
                    }
                    if geometry.maximized {
                        commands.push(WindowCommand::SetMaximized {
                            id,
                            maximized: true,
                        });
                    }
                }
            }
            _ => {}
        }
        commands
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
        let storage = Storage::new(paths.data()).with_vault(vault::system());
        let model = Model::load(storage, send.clone(), now_ms());
        if model.settings().check_updates {
            send(Msg::CheckUpdate);
        }
        Ok(Self {
            model,
            view: None,
            wake_at: None,
            window: (false, false),
            normal: None,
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

    fn window_event(
        &mut self,
        event: &WindowEvent,
        _: &RuntimeProgramContext<Msg>,
    ) -> RuntimeProgramUpdate {
        match event {
            WindowEvent::Ready { id, geometry } => {
                self.normal = Some(*geometry);
                RuntimeProgramUpdate {
                    window_commands: self.window_commands(*id),
                    ..RuntimeProgramUpdate::default()
                }
            }
            WindowEvent::Resized { geometry, .. } | WindowEvent::Moved { geometry, .. } => {
                if !self.window.1 {
                    self.normal = Some(*geometry);
                }
                RuntimeProgramUpdate::default()
            }
            _ => RuntimeProgramUpdate::default(),
        }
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
        self.quit(id)
    }

    fn theme(&self) -> Arc<CompiledTheme> {
        theme::theme(self.model.settings().appearance == Appearance::Dark)
    }
}
