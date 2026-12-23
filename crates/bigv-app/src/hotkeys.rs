//! 全局快捷键：游戏在前台时也能换提词、暂停。目前只有 Windows 实现。

#[cfg(windows)]
use crate::model::Msg;
use crate::ui::Sender;

pub const SUPPORTED: bool = cfg!(windows);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hotkey {
    NextDirection,
    TogglePaused,
}

impl Hotkey {
    pub const ALL: [Self; 2] = [Self::NextDirection, Self::TogglePaused];

    pub fn label(self) -> &'static str {
        match self {
            Self::NextDirection => "换一个提词",
            Self::TogglePaused => "暂停或继续",
        }
    }

    /// 与直播台里的单键对应：N 和 P。
    pub fn keys(self) -> &'static str {
        match self {
            Self::NextDirection => "Ctrl+Alt+N",
            Self::TogglePaused => "Ctrl+Alt+P",
        }
    }

    #[cfg(windows)]
    fn message(self) -> Msg {
        match self {
            Self::NextDirection => Msg::NextDirection,
            Self::TogglePaused => Msg::TogglePaused,
        }
    }
}

/// 占用着全局快捷键；丢弃时释放。
pub struct Hotkeys {
    #[cfg(windows)]
    thread: u32,
}

#[cfg(not(windows))]
impl Hotkeys {
    pub fn listen(_: Sender) -> Option<Self> {
        None
    }
}

#[cfg(windows)]
impl Hotkeys {
    /// 在自己的线程里注册并等按键；被其他程序占用的会通过 [`Msg::HotkeysTaken`] 说明。
    pub fn listen(send: Sender) -> Option<Self> {
        use windows_sys::Win32::System::Threading::GetCurrentThreadId;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
            MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, RegisterHotKey, UnregisterHotKey,
        };
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GetMessageW, MSG, PM_NOREMOVE, PeekMessageW, WM_HOTKEY, WM_USER,
        };

        let (ready, started) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut message = MSG::default();
            // SAFETY: 指针在调用期间有效；快捷键不绑定窗口，消息进入本线程的队列。
            unsafe {
                // 先建立消息队列，之后别的线程才能通知本线程退出。
                PeekMessageW(
                    &mut message,
                    std::ptr::null_mut(),
                    WM_USER,
                    WM_USER,
                    PM_NOREMOVE,
                );
                let _ = ready.send(GetCurrentThreadId());
                let taken: Vec<_> = Hotkey::ALL
                    .into_iter()
                    .enumerate()
                    .filter(|(id, hotkey)| {
                        let key = u32::from(match hotkey {
                            Hotkey::NextDirection => b'N',
                            Hotkey::TogglePaused => b'P',
                        });
                        let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                        RegisterHotKey(std::ptr::null_mut(), *id as i32, modifiers, key) == 0
                    })
                    .map(|(_, hotkey)| hotkey.keys())
                    .collect();
                send(Msg::HotkeysTaken(taken));
                // 收到 WM_QUIT 返回 0，出错返回 -1。
                while GetMessageW(&mut message, std::ptr::null_mut(), 0, 0) > 0 {
                    if message.message == WM_HOTKEY
                        && let Some(hotkey) = Hotkey::ALL.get(message.wParam)
                    {
                        send(hotkey.message());
                    }
                }
                for id in 0..Hotkey::ALL.len() {
                    UnregisterHotKey(std::ptr::null_mut(), id as i32);
                }
            }
        });
        let thread = started.recv().ok()?;
        Some(Self { thread })
    }
}

#[cfg(windows)]
impl Drop for Hotkeys {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::WindowsAndMessaging::{PostThreadMessageW, WM_QUIT};
        // SAFETY: 只向自己启动的线程投递退出消息；线程已结束时调用失败，没有副作用。
        unsafe {
            PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
        }
    }
}
