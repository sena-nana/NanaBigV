# 开发启动

## 环境

- Rust stable，1.98 或更高（`rust-toolchain.toml` 会自动选择）。
- Linux 还需要声音、窗口与 Vulkan 依赖：

```bash
sudo apt-get install --no-install-recommends -y libasound2-dev libx11-dev libx11-xcb-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxrandr-dev libxinerama-dev libxcursor-dev libxi-dev libvulkan1 mesa-vulkan-drivers
```

首次构建会从 GitHub 拉取 NanaUI 和 sherpa-onnx 的预编译库。连不上时，先手动下载构建日志里提到的压缩包，再把 `SHERPA_ONNX_ARCHIVE_DIR` 指向它所在的目录。

## 运行

```bash
cargo run -p bigv-app
```

练习需要一个 OpenAI 兼容的模型，本地服务也可以；直播不需要模型就能打开。

## 结构

```text
crates/bigv-core/src/     直播逻辑，见架构文档的模块表
crates/bigv-speech/src/   主播语音：麦克风采集、断句、本地识别、模型下载
crates/bigv-app/src/
├── main.rs               窗口与应用标识
├── app.rs                NanaUI 宿主接口：消息、定时唤醒、退出、主题
├── model.rs              应用状态：消息 → 引擎 / 后台任务 / 落盘 → 发布
├── ui.rs                 页面读取的信号
├── shell.rs              外壳、全局提示、确认框、快捷键，以及界面测试
├── voice.rs              主播语音的状态与后台线程
├── navigation.rs         直播台与管理界面里的位置
├── hotkeys.rs            全局快捷键（仅 Windows）
├── screen.rs             截取主屏幕（仅 Windows）
├── update.rs             检查、下载和安装更新
├── theme.rs              深浅主题的颜色、圆角和阴影
├── widgets.rs            页面骨架、表单行与小部件
├── card_activation.rs    补上 NanaUI 可选卡片的点击处理
└── pages/                直播台 live/，管理界面 manage.rs 及其各页
```

## 验证

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

界面测试用 NanaUI 的无窗口文档挂载全部页面，不需要显卡。布局和观感仍需在真实窗口里确认。

识别效果用真实模型核对，默认跳过。模型目录可以直接用应用下载好的 `speech` 目录：

```bash
BIGV_SPEECH_DIR=<模型目录> BIGV_SPEECH_WAVS=<16 kHz 单声道 WAV 目录> cargo test -p bigv-speech -- --ignored --nocapture
```

观众反应、提词和分析也可以用真实模型跑一遍：同一个故事拖沓和清楚各讲一次，打印全过程并比较反应；再模拟一段直播，看提词的方向。

```bash
BIGV_MODEL_URL=<接口地址> BIGV_MODEL=<模型名> BIGV_MODEL_KEY=<密钥，可不填> cargo test -p bigv-core --test real_model -- --ignored --nocapture --test-threads 1
```

凭据库和截屏的测试只在 Windows 上编译运行，由 CI 覆盖。

## 文档站

```bash
cd docs
npm ci
npm run dev
```

## 发布

1. 改根目录 `Cargo.toml` 的 `workspace.package.version`，提交。
2. 推送同版本的标签，例如 `v0.2.0`。标签和版本号不一致时构建会失败，因为应用按版本号判断要不要更新。
3. CI 在 Windows 上测试并构建，把 `NaNaBigV-<版本>-setup.exe` 和 `nanabigv-windows-x64.zip` 附到草稿 Release。
4. 检查后手动发布。发布前，已安装的应用看不到这个版本；预发布版本也不会提示。

安装脚本是 `packaging/installer.nsi`，装了 NSIS 就能在本地构建，Linux 上也可以。安装包的文件名必须以 `-setup.exe` 结尾，应用靠它找安装包。解压版的 DLL 必须和 exe 放在同一目录。

## 升级 sherpa-onnx

版本在 `crates/bigv-speech/Cargo.toml` 里固定。升级后在 Windows 上确认 DLL 齐全，并跑一遍上面的真实模型测试。

## 升级 NanaUI

同时修改 `Cargo.toml` 里所有 NanaUI 条目的 `rev`，再更新锁文件。更新后确认 winit 版本与 NanaUI 自己的 `Cargo.lock` 一致，并在真实窗口里检查直播台和管理界面。
