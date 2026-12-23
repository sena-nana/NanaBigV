# NaNaBigV 文档

NaNaBigV 是面向主播的本地直播辅助应用：根据主播说的话生成模拟观众互动，弹幕默认只给主播看，同时提供提词和冷场救急。它不接入真实平台，也不把模拟互动包装成真实观众。

V1 固定为本地单机、单直播间、单操作者。主播语音是主输入，Echo-Live 与视觉上下文是增强源；模型接口固定为 OpenAI 兼容 HTTP；互动类型固定为 `danmaku`、`gift`、`super_chat`、`membership`。

产品说明、页面和快捷键见仓库根目录的 README。

## 文档索引

- [产品定位](/product)
- [架构文档](/architecture)
- [开发 TODO](/todo)
- [开发启动](/guide/development)
- [2026-12 整体检查](/review-2026-12)
