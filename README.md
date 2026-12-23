# NaNaBigV

NaNaBigV 是一个面向主播的本地直播辅助产品，用于直播演练、冷场救场、弹幕灵感、互动节奏控制和控场提词。

系统以主播语音文本为主输入，Echo-Live 作为增强输入，请求 OpenAI 兼容接口生成模拟观众互动，经过安全规则、质量过滤和人工审核后上屏。

桌面应用由 Rust 和 [NanaUI](https://github.com/sena-nana/NanaUI) 实现，不含 WebView 和前端工具链。

## 现状

- 主播语音在本机识别，声音不保存也不上传；首次使用要在“设置 → 主播语音”里下载约 156 MB 的识别模型。没有模型时可以手动输入，或连接 Echo-Live。
- 互动只显示在应用内的时间线，尚无 OBS 或 blivechat 输出。
- 没有配置模型时使用本地模板，内容固定，不会回应具体的话。

## 页面

- 直播台：单列，可以收窄放在 OBS 旁边。上方是状态和提词，中间是时间线，下方依次是当前候选、输入框和冷场救急；键盘即可采用、改写、忽略。

右上角齿轮进入管理界面：

- 直播内容：方案总览，点卡片选择观众组和话题卡，按标签增删希望聊到和不要提到的词；观众组、话题卡、梗库和直播大纲由所有方案共用。
- 回看：按场次和话轮回看互动记录；4 层长期记忆，包括等待确认的记忆。
- 设置：主播语音、生成模型、输出与节奏、安全规则、质量过滤、Echo-Live、外观和演练。

直播台快捷键：

| 按键 | 作用 |
| --- | --- |
| `A` 或 `Ctrl+Enter` | 采用当前候选（`Ctrl+Enter` 在输入框里也有效） |
| `E` | 改写，`Enter` 上屏 |
| `X` | 忽略 |
| `↑` `↓` | 切换候选 |
| `P` | 暂停或继续 |
| `Esc` | 取消改写，或离开输入框回到审核 |

## 非目标

- 多直播间并发管理。
- 云端编排、多租户或团队协作后台。
- 真实平台运营后台、账号体系或平台级权限管理。
- OBS / VTube Studio 深度集成、模板市场、素材库和完整直播复盘时间线。
- 首版即重度插件化或厂商私有协议适配。

## 文档

- [架构文档](./docs/architecture.md)
- [开发 TODO](./docs/todo.md)
- [2026-12 整体检查](./docs/review-2026-12.md)
- [开发启动](./docs/guide/development.md)
- [Agent 协作规范](./AGENTS.md)
- [视觉设计标准](./DESIGN.md)

## 上游项目致谢

### Echo-Live

- 致谢：[sheep-realms/Echo-Live](https://github.com/sheep-realms/Echo-Live) 是一个基于 Echo 的、面向无声系虚拟主播直播的仿视觉小说对话框 OBS 插件；NaNaBigV 将其视为可选增强输入源，而不是内置替代物。
- 许可说明：Echo-Live 仓库当前标注为 GPL-3.0，实际接入或二次分发时需要单独遵循其上游许可与文档约束。

### blivechat

- 致谢：[xfgryujk/blivechat](https://github.com/xfgryujk/blivechat) 提供了用于 OBS 的 B 站直播评论栏与前端渲染思路，NaNaBigV 参考其事件呈现方向；当前版本不包含其代码，OBS 输出接入时再评估。
- 许可说明：blivechat 仓库当前标注为 MIT，NaNaBigV 以后引用或改造相关实现时应保留必要的上游归属与许可信息。

## 本地命令

需要 Rust stable（1.98 或更高）。

```bash
cargo run -p bigv-app
cargo test --workspace
```

环境准备、文档站和发布见[开发启动](./docs/guide/development.md)。
