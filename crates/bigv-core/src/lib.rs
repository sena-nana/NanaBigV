//! NaNaBigV 的直播逻辑，不依赖界面。
//!
//! 练习：主播说话 → [`transcript`] 文字稿 → [`audience`] Agent 观众决定反应 →
//! [`safety`] 闸门 → 按节奏出现；结束后由 [`analysis`] 对照文字稿给出建议。
//! 直播：主播说话和 [`bilibili`] 真实弹幕 → [`prompter`] 提词板。
//! 状态机在 [`engine`]，由调用方提供时间和异步结果，因此全部可以单测。

pub mod analysis;
pub mod audience;
pub mod bilibili;
pub mod clock;
pub mod config;
pub mod echo_live;
pub mod engine;
pub mod memory;
pub mod prompter;
pub mod provider;
pub mod safety;
pub mod storage;
pub mod transcript;
pub mod vault;
pub mod vision;
