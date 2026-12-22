# GK-Shot

由 **GuoKe** 开发的 Windows 截图、钉图、离线文字识别与智能录屏编辑工具。

![主窗口](docs/screenshot-main.png)

## v0.0.1

**一份完整的 Windows x64 包。** 截图主程序与工作室桌面窗口均由 Rust 驱动。工作室使用系统 WebView2 显示多轨编辑器，项目与录制服务使用包内 Node.js 运行。无需安装 Node.js 或另装录屏插件。

- 顶部导航、下方内容区，包含截图、录屏工作室、历史、快捷键和设置。
- 全新 G 字标、无边框窗口和自定义最小化、最大化、关闭按钮；支持启动后自动最小化到托盘。
- 点击快捷键按钮录入新组合，预览后保存；检测重复和系统占用，失败时保留原组合。Esc 或切换页面取消修改。
- 截图框选后点击 **钉在屏幕**，或按 **Shift+Enter / Ctrl+T**，立即生成置顶贴图。贴图可拖动、缩放、旋转、调节透明度。
- 所有设置滑条显示实时数值与单位。
- 默认使用随软件打包的 **RapidOCR / PP-OCRv4** 本地识别模型；低置信度图片会尝试放大、对比度和深色背景增强。长图按重叠区域分块识别。未找到引擎或指定其他系统语言时，使用 Windows OCR。
- 窗口右下角显示版本号和开发者 GuoKe。
- 贴图开启鼠标穿透后，从主窗口点击 **恢复贴图操作**，或右键托盘选择 **恢复所有贴图鼠标操作**，即可关闭穿透并保留位置、缩放。
- 录屏工作室支持屏幕/窗口录制，系统声音、麦克风、摄像头分别开关与配置；录制后自动进入视频编辑器。
- 「快捷键」页可分别修改打开工作室、开始/停止录屏、暂停/继续录屏的全局组合键。
- 历史页显示截图和录屏，支持分类筛选、打开已有剪辑项目、定位文件；移除记录保留原文件，重启后也不会重新出现。现有默认目录及当前自定义目录中的录屏会自动补入。
- 根据光标操作生成智能缩放，支持时间线调整、多轨剪辑、变速、标注、字幕、背景、圆角、阴影、摄像头画中画、光标效果及 MP4/GIF 导出。

![录屏工作室](docs/screenshot-studio.png)

## 运行

将 `.7z` 完整解压到新目录，打开 `GK-Shot.exe`；源码构建后位于 `target/windows-x64/GK-Shot.exe`。请保留旁边的 **ocr**（识别引擎和模型）与 **studio**（录屏编辑器）文件夹及许可文件。用户无需安装 Python。OCR 在本地运行，首次生成视频字幕需要下载语音模型。工作室需要 Microsoft Edge WebView2 Runtime；缺少时请安装微软官方常青版运行时。升级前退出旧程序，建议解压到新目录，避免残留旧版浏览器文件。旧项目、历史和录制设置仍从原用户目录读取；编辑器主题等网页本地偏好可能需重设。

- 配置：`%APPDATA%\GK-Shot\config.json`
- 历史索引：`%APPDATA%\GK-Shot\history.json`
- 录屏工作室配置：`%APPDATA%\GK-Shot Studio`
- 默认图片目录：`图片\GK-Shot`
- 系统 OCR 备用引擎依赖 Windows 对应语言的 OCR 组件。设置里的语言留空时自动中英文；如需其他语言，填写已安装的语言标签。

## 默认快捷键

| 操作 | 快捷键 |
|---|---|
| 截图 | Ctrl+Alt+A |
| 剪贴板钉图 | Ctrl+Alt+V |
| 长截图 | Ctrl+Alt+S |
| 录屏与编辑 | Ctrl+Alt+R |
| 开始 / 停止录屏 | Ctrl+Alt+F9 |
| 暂停 / 继续录屏 | Ctrl+Alt+F10 |
| 截图识字 | Ctrl+Alt+O |
| 取色器 | Ctrl+Alt+C |
| 屏幕标尺 | Ctrl+Alt+M |
| 显示主窗口 | Ctrl+Alt+F |

截图选区内：Enter / Ctrl+C 复制，Ctrl+S 保存，Shift+Enter / Ctrl+T 钉图，Esc 取消。
支持矩形、椭圆、箭头、直线、画笔、荧光笔、文字、序号、马赛克、模糊、裁剪、撤销与重做。

录屏快捷键使用工作室当前选择的画面、声音和摄像头设置；尚未选择画面时会提示选择。暂停快捷键在未录制时不执行操作。所有组合键均可在主窗口「快捷键」页点击录入并保存。

![录屏历史](docs/screenshot-history.png)

## 构建

要求 Windows 10/11 x64、Rust 1.89+、Python 3.10+、Node.js 22.22.1 和 npm。首次构建联网下载固定版本的编辑器源码、工作室服务运行时和原生录制组件。Rust 宿主在 `studio-host`；构建时不下载 Electron SDK。

```powershell
# 引擎已经在 assets/ocr 内；需要重新下载时运行：
powershell -ExecutionPolicy Bypass -File tools/setup_ocr.ps1

# 编译并将程序、模型、说明和许可复制到 target/windows-x64：
powershell -ExecutionPolicy Bypass -File tools/build.ps1

# 生成 target/release-assets 下的 Windows x64 完整 7z 包及 SHA256：
powershell -ExecutionPolicy Bypass -File tools/package.ps1
```

## 验证

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File tools/e2e_ui.ps1
cargo run -- --selftest
powershell -ExecutionPolicy Bypass -File tools/e2e_test.ps1
powershell -ExecutionPolicy Bypass -File tools/e2e_test_modes.ps1
python tools/check_studio.py --record
```

界面端到端脚本会模拟鼠标键盘，请在本机桌面且测试窗口保持前台时运行。录屏工作室构建后可用 `python tools/check_studio.py` 核对宿主、引擎完整性和无窗口启动，或在本机用 `python tools/check_studio.py --record` 录制测试窗口并验证 MP4 / GIF 导出。验证结果及未覆盖的设备检查见 `docs/validation.md`。

OCR 回归样本位于 `tools/fixtures/ocr`，覆盖 12–14px 中英文、深色背景和低对比度。极小或模糊字形仍可能有误识别；涉及数字等重要内容请核对原图。

## 许可

主程序许可见 [LICENSE](LICENSE)。录屏工作室基于 [OpenScreen 2.5.0](https://github.com/getopenscreen/openscreen/tree/v2.5.0) 的 MIT 源码，使用 WebView2、Radix UI 等 React 组件和随包提供的 Node.js 服务引擎，并保留原始许可及第三方声明。构建来源和原生组件校验值见发行包 `studio/resources/GK-STUDIO-BUILD.json`。第三方识别引擎及模型的说明与原始许可位于 `ocr/THIRD-PARTY.md`、`ocr/licenses`；源码中位于 `assets/ocr`。
