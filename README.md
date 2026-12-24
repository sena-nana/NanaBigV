# NaNaBigV

NaNaBigV 是主播的直播陪练和提词板，在本地运行：下播时对着 Agent 观众练习引导话题、讲故事，练完得到分析；直播时根据观众反应和话题库提示怎么接。

所有内容只给主播看，不输出到直播画面。取舍见[产品定位](./docs/product.md)。

桌面应用由 Rust 和 [NanaUI](https://github.com/sena-nana/NanaUI) 实现，不含 WebView 和前端工具链。

## 使用前

- **安装**：Windows 用 `-setup.exe` 安装包，装过之后可以在应用里更新；也可以解压 zip 直接用。安装包没有代码签名，首次运行时 Windows 会提示来源未知。
- **模型**：在“设置 → 模型”填写 OpenAI 兼容接口。没有模型不能练习；直播时提词板只显示话题库原文。
- **主播语音**：在本机识别，声音不保存也不上传。首次使用要在“设置 → 主播语音”下载约 156 MB 的识别模型。没有时可以手动输入，或连接 Echo-Live。
- **B 站直播间**：需要自己在 B 站直播开放平台申请密钥，填到“设置 → B 站直播间”。只读弹幕、礼物、SC 和舰长。

- **视觉上下文**（可选，默认关闭，仅 Windows）：定时把主屏幕截图发给模型，概括成一句话给观众和提词板当背景。需要能看图片的模型。

你说的话和弹幕文字会发给你配置的模型，观众昵称不发。Windows 上密钥存在系统凭据管理器里，其他系统是数据目录里的明文文件。启动时会向 GitHub 查询有没有新版本，可以关掉。

模型越强，观众反应、分析和提词越有用。实测 Qwen3 8B 勉强够用，4B 不行。

还没有连过真实的 B 站直播间，也没有在 Windows 上完整试用过，见[开发 TODO](./docs/todo.md)。

## 页面

- 直播台：开始前选方案，然后练习或直播。练习时弹幕占主要位置，直播时提词板占主要位置，还可以收成约 360 宽的窄窗放在游戏旁边。
- 管理：右上角齿轮进入。
  - 直播内容：方案、观众组、话题库和梗库。
  - 回看：最近 30 场练习的分析和文字稿，长期记忆。
  - 设置：主播语音、模型、练习节奏、安全与质量、B 站直播间、Echo-Live、视觉上下文、窗口与快捷键、外观与数据。

快捷键：

| 按键 | 作用 |
| --- | --- |
| `N` | 换一个提词 |
| `P` | 暂停或继续 |
| `Esc` | 离开输入框 |
| `Ctrl+Alt+N`、`Ctrl+Alt+P` | 同上，其他窗口在前面时也响应；只支持 Windows，需要在设置里打开 |

## 非目标

- 多直播间并发管理。
- 云端编排、多租户或团队协作后台。
- 真实平台运营后台、账号体系或平台级权限管理。
- 把模拟弹幕输出到直播画面，或代发弹幕。
- OBS / VTube Studio 集成、模板市场和素材库。
- 首版即重度插件化或厂商私有协议适配。

## 文档

- [产品定位](./docs/product.md)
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

- 致谢：[xfgryujk/blivechat](https://github.com/xfgryujk/blivechat) 提供了用于 OBS 的 B 站直播评论栏与前端渲染思路，NaNaBigV 参考其事件呈现方向；B 站弹幕接入方式也参考了它和 blivedm；当前版本不包含其代码。
- 许可说明：blivechat 仓库当前标注为 MIT，NaNaBigV 以后引用或改造相关实现时应保留必要的上游归属与许可信息。

## 本地命令

需要 Rust stable（1.98 或更高）。

```bash
cargo run -p bigv-app
cargo test --workspace
```

环境准备、文档站和发布见[开发启动](./docs/guide/development.md)。
