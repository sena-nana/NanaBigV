//! 应用里能去的地方：直播台，或管理界面的某一处。

/// 当前显示的界面。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Page {
    Live,
    Manage(Place),
}

/// 管理界面的一处。`None` 表示没指定具体哪一项，显示默认的一项。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    Plan(Option<String>),
    Groups(Option<String>),
    Topics(Option<String>),
    Script,
    /// 一场练习的分析和文字稿。
    Practice(Option<u64>),
    Memory(Layer),
    Voice,
    Model,
    Pacing,
    Safety,
    Bilibili,
    Vision,
    EchoLive,
    Window,
    General,
}

/// 长期记忆的一层，或等待确认的内容。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layer {
    Waiting,
    Host,
    Facts,
    Audiences,
    Recaps,
}
