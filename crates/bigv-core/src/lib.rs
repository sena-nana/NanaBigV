//! NaNaBigV 直播互动引擎。
//!
//! 主链路：主播语音 / Echo-Live → [`context`] 滑动窗口 → [`planner`] 编排 →
//! [`prompt`] 批量生成（或 [`local`] 本地兜底）→ [`safety`] 闸门 → 候选审核或
//! 自动投递 → 记录与 [`memory`] 写回。状态机在 [`engine`]，由调用方提供时间和
//! 异步结果，因此全部可以单测。

pub mod clock;
pub mod config;
pub mod context;
pub mod demo;
pub mod echo_live;
pub mod engine;
mod local;
pub mod memory;
pub mod planner;
pub mod prompt;
pub mod provider;
mod rng;
pub mod safety;
pub mod storage;
pub mod timeline;
