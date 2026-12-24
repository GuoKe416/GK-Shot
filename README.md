<p align="center">
  <img src="docs/banner.jpg" alt="GK-Shot — 截下画面，讲清重点。" width="100%">
</p>

<p align="center">
  <strong>Windows 截图与录屏工具，支持贴图置顶、离线 11 语言 OCR 和智能缩放剪辑。</strong>
</p>

<p align="center">
  <a href="https://github.com/GuoKe416/GK-Shot/releases/latest"><img alt="最新版本" src="https://img.shields.io/github/v/release/GuoKe416/GK-Shot?style=flat-square&amp;label=Release&amp;color=137866"></a>
  <img alt="Windows 10 / 11 x64" src="https://img.shields.io/badge/Windows-10%20%2F%2011%20x64-2463B3?style=flat-square">
  <a href="https://github.com/GuoKe416/GK-Shot/releases"><img alt="累计下载次数" src="https://img.shields.io/github/downloads/GuoKe416/GK-Shot/total?style=flat-square&amp;label=Downloads&amp;color=137866"></a>
  <a href="https://github.com/GuoKe416/GK-Shot/stargazers"><img alt="GitHub Stars" src="https://img.shields.io/github/stars/GuoKe416/GK-Shot?style=flat-square&amp;label=Stars&amp;color=E0A034"></a>
</p>

<p align="center">
  <a href="https://github.com/GuoKe416/GK-Shot/releases/latest"><strong>下载 Windows 版</strong></a> ·
  <a href="#上手指南">上手指南</a> ·
  <a href="#快捷键">快捷键</a> ·
  <a href="#从源码构建">从源码构建</a> ·
  <a href="https://github.com/GuoKe416/GK-Shot/issues">反馈问题</a>
</p>

![GK-Shot 录屏工作室：编辑路线演示，时间线上可见两个不同倍率的缩放片段](docs/screenshot-editor.png)

## 上手指南

1. 打开 [最新 Release](https://github.com/GuoKe416/GK-Shot/releases/latest)，选择 Windows x64 **安装版**（`Setup.exe`）或**便携版**（`.7z`）。两者都包含本地 OCR 与录屏工作室。
2. 安装版直接运行安装向导；便携版请完整解压到新目录，保留 `ocr` 和 `studio` 文件夹，双击 **`GK-Shot.exe`**。无需单独安装 Node.js 或 Python。
3. 按 <kbd>Ctrl</kbd> + <kbd>Alt</kbd> + <kbd>A</kbd> 框选屏幕。按 <kbd>Enter</kbd> 复制，或按 <kbd>Shift</kbd> + <kbd>Enter</kbd> 将截图钉在屏幕上。

当前版本 **0.3.1**：改进鼠标居中智能缩放、局部区域长截图与懒加载等待，增加历史分页和跨页批量管理，并优化 OCR 模型复用与通知体验。完整改动见 [更新日志](docs/release-notes.md)。

> 录屏工作室使用系统的 [Microsoft Edge WebView2 运行时](https://developer.microsoft.com/microsoft-edge/webview2/#download)。若系统缺少该组件，请安装常青版（Evergreen）。11 种语言的 OCR 模型随包提供。安装和启动不会自动下载视频组件；首次使用录屏或视频编辑时，会提示确认下载约 49.4 MiB 的组件，确认后主窗口底部显示下载进度。优先使用 npmmirror 国内镜像，失败后切换同文件的 GitHub 备用源；支持断点续传、校验和重试，后续使用复用本地缓存。取消下载仍可正常截图与 OCR；实际速度取决于网络。首次生成视频字幕还需下载语音模型。

## 截图与识字

| 场景 | 操作 |
| --- | --- |
| 对照两份资料 | 框选参考内容后钉在屏幕上，拖动到合适位置，调整缩放和透明度。需要操作下层窗口时可开启鼠标穿透。 |
| 提取图片里的文字 | 按 `Ctrl+Alt+O` 框选文字，识别后直接复制或贴为文字。11 种语言由本地 RapidOCR 与 PP-OCRv5 处理，无需安装 Windows OCR 语言包。 |
| 说明操作步骤 | 用箭头、序号、高亮和文字标出重点，用马赛克或模糊遮挡敏感信息。 |
| 保存长页面 | 按 `Ctrl+Alt+S` 选取滚动区域，连续捕捉并拼接内容；自动滚动会等待页面稳定，连续无新内容时自动完成，持续无法拼接时暂停。 |

截图编辑采用紧凑图标工具栏，悬停可查看功能。选区完成后默认为移动状态，可拖动区域改变位置，拖动边框或八个手柄调整大小；按 `V` 返回移动模式。选择文字工具后，在选区中点击即可直接输入，按 `Enter` 或点击输入框外提交。工具栏还提供顺时针 90° 旋转、保存文件和滚动截图入口。识字、图中翻译和二维码处理时，图片上显示扫描光带，窗口保持显示；选区后随时按 `Esc` 退出。文字贴图会按实际字形计算背景留白，悬停时在内容外部右上角显示复制和移除图标。

<details>
<summary>查看截图主窗口</summary>

![截图主窗口与常用工具](docs/screenshot-main.png)

</details>

截图文件默认不自动保存，可在设置中开启；手动保存始终可用。长截图默认等待页面持续无变化 10 秒并经过多次滚动确认后结束，设置中可调整为 3–30 秒；侧栏实时预览已拼接内容，完成后可使用滚轮移动、Ctrl+滚轮缩放、中键或移动工具拖动，支持 100% 与适应窗口。

历史以每行 5 个缩略图展示，每页 100 条，蓝色标签表示截图，紫色标签表示录屏。悬停可复制、钉图、编辑、识字、定位或移除；「批量管理」支持全选本页、反选、跨页选择、批量导出和批量移除，导出同名文件会另存新名称。

## 截图翻译

- **图中翻译**：框选后点击工具栏的「翻译」，在原文字位置查看译文。左侧保留原图，右侧显示译图，可复制、保存或钉在屏幕上。
- **文字对照**：按 `Ctrl+Alt+O` 框选，左侧保留截图，右侧校对原文；点击「翻译」后，右侧分区显示原文与译文，可分别复制或贴为文字。二维码识别也采用左图右结果布局。
- **识别语言**：简体中文、繁體中文、英语、日语、韩语、法语、德语、西班牙语、葡萄牙语、意大利语和俄语均有内置离线模型。在「设置 → 文字识别」选择默认语言，或在结果窗口切换「原文语言」后点击「重新识别」。通用模式适合中、繁、英、日混合文字，其他语言请选择对应项。
- **语言与服务**：「设置 → 翻译」中可选 11 种目标语言，默认简体中文。识别在本地完成，翻译时只发送文字，默认使用微软 Edge 网页翻译接口，服务可用性以微软为准。「设置 → 通用」单独控制界面语言。

<details>
<summary>自定义翻译接口</summary>

在翻译服务中选择「自定义接口」，填写完整 HTTPS 地址（本机服务也支持 HTTP），可选填 Bearer 密钥并点击保存。密钥由 Windows 当前用户加密保护。更换地址后请重新填写密钥。

请求为 `POST`，JSON 示例：`{"q":["Hello","World"],"source":"auto","target":"zh-Hans","format":"text"}`。返回 `{"translatedText":["你好","世界"]}`，译文数量和顺序须与输入一致。单批最多 50 段、4500 个 UTF-16 单元。

</details>

## 录屏与剪辑

**录屏笔记**：在主窗口点击「录屏便签」，或点击工作室录制页右上角的笔记图标，打开基于 OpenScreen 的笔记与提词器。支持 Markdown 输入快捷操作、格式工具、`Ctrl+V` 粘贴图片、自动滚动、字号与镜像设置。窗口无边框、默认置顶，顶部可拖动，并可通过滑条或数值设置 20%–100% 透明度。文字与图片自动保存在本机，旧版便签会迁移到新笔记。Windows 10 2004 及以上版本支持将笔记排除在录制画面之外，录屏会显示其背后的内容；系统不支持时会提示并停止显示笔记。

1. **选择录制内容。** 按 `Ctrl+Alt+R` 打开工作室，选择显示器或窗口。系统音频、麦克风、摄像头和键盘按键显示可以分别开关。按键显示在视频左下角，每条保留 3 秒，最多显示最近 3 条。
2. **录制演示。** 按 `Ctrl+Alt+F9` 开始录制，按 `Ctrl+Alt+F10` 暂停或继续。再次按 `Ctrl+Alt+F9` 停止并进入编辑器。
3. **突出关键操作。** 开启自动缩放后，工作室会根据鼠标操作生成缩放片段。可以在时间线上微调焦点、倍率和持续时间，再裁剪、设置 0.25–16 倍速或添加字幕与标注。转录进度显示在顶部，可收起详情继续剪辑或最小化窗口；请保持编辑器运行。
4. **导出或继续编辑。** 调整背景、圆角、阴影和摄像头画中画，设置自定义文件名并导出 MP4 或 GIF。之后可在 **历史 → 录屏 → 打开编辑** 回到已有项目。

<details>
<summary>查看录制设置与录屏历史</summary>

![选择录制来源，独立配置声音、摄像头和自动缩放](docs/screenshot-studio.png)

![录屏历史中的打开编辑、定位文件及移除记录](docs/screenshot-history.png)

</details>

## 快捷键

在主窗口的 **快捷键** 页，点击要修改的组合键，按下新组合并保存。按 `Esc` 取消录入。若组合键重复或被系统占用，原设置会保留。

| 截图与工具 | 默认快捷键 | 录屏与窗口 | 默认快捷键 |
| --- | --- | --- | --- |
| 区域截图 | `Ctrl+Alt+A` | 打开录屏工作室 | `Ctrl+Alt+R` |
| 剪贴板贴图 | `Ctrl+Alt+V` | 开始 / 停止录屏 | `Ctrl+Alt+F9` |
| 长截图 | `Ctrl+Alt+S` | 暂停 / 继续录屏 | `Ctrl+Alt+F10` |
| 截图识字 | `Ctrl+Alt+O` | 显示主窗口 | `Ctrl+Alt+F` |
| 取色器 | `Ctrl+Alt+C` | 屏幕标尺 | `Ctrl+Alt+M` |

**截图选区完成后：** 在画面上双击（避开工具栏）可复制当前编辑结果并关闭截图层；也可按 `Enter` 或 `Ctrl+C` 完成。`Ctrl+S` 保存，`Shift+Enter` 或 `Ctrl+T` 钉图，`Esc` 取消。

## 常见问题

**贴图开启鼠标穿透后，怎么恢复？**

按 `Ctrl+Alt+F` 打开主窗口，点击右上角的 **恢复贴图操作**，或右键托盘图标，选择 **恢复所有贴图鼠标操作**。贴图的位置和缩放会保留。

**移除历史记录会删除原文件吗？**

移除时会显示确认框，默认只移除历史记录。可勾选「同时删除原文件」将所选文件移入 Windows 回收站，无法回收时由系统进一步确认；取消或删除失败的项目会保留在历史中。单条、批量移除与清空历史使用相同规则。

**如何升级，配置和录屏存在哪里？**

启用「启动后最小化到托盘」时，会显示短暂启动提示，点击可打开主窗口。启动 1 分钟后自动检查更新，此后每 24 小时检查一次，也可在「设置 → 软件更新」手动检查。退出旧版后，运行新版安装包或把便携版解压到新目录。保留原始录屏文件及同目录下的光标、摄像头和会话数据，方便后续编辑。跨版本升级时，编辑器主题等本地偏好可能需要重新设置。

| 内容 | 默认位置 |
| --- | --- |
| 截图 | Windows「图片」目录下的 `GK-Shot` 文件夹 |
| 配置与历史索引 | `%APPDATA%\GK-Shot\config.json`、`%APPDATA%\GK-Shot\history.json` |
| 录屏原文件 | `%APPDATA%\GK-Shot Studio\recordings`，可在工作室修改 |
| 剪辑项目 | `%APPDATA%\GK-Shot Studio\projects` |

## 从源码构建

在 Windows x64 上准备 Rust 稳定版（MSVC 工具链）、Visual Studio C++ 构建工具、Windows SDK、Python 3.10+、Node.js 22.22.1 和 npm。原生视频渲染器还需要 LLVM 的 `libclang.dll`，可安装 LLVM 并配置 `LIBCLANG_PATH`，或执行 `python -m pip install --target target/studio-build/build-tools libclang==18.1.1`。制作安装包需 NSIS 3（将 `makensis.exe` 加入 PATH）。首次构建会下载并校验固定版本的工作室源码、FFmpeg 开发文件与原生组件；视频渲染器从定制后的 Rust 源码编译，开发文件不会打入安装包。

```powershell
git clone https://github.com/GuoKe416/GK-Shot.git
cd GK-Shot
cargo test --locked
powershell -NoProfile -ExecutionPolicy Bypass -File tools/build.ps1
python tools/check_studio.py
powershell -NoProfile -ExecutionPolicy Bypass -File tools/package.ps1
```

- **运行程序：** `target/windows-x64/GK-Shot.exe`
- **发布产物：** `target/release-assets/` 下的 `.7z` 便携包、`Setup.exe` 安装包与 `SHA256SUMS.txt`
- **录屏回归：** 在交互式桌面运行 `python tools/check_studio.py --record`，使用专用测试窗口验证录制、历史、缩放与 MP4/GIF 导出。详见 [验证记录](docs/validation.md)。

截图主程序和工作室桌面宿主由 Rust 实现。工作室使用系统 WebView2 展示 React 编辑器，随包提供的 Node.js 服务负责项目管理与原生音视频组件的调用。

标准安装包与便携包均不内置 FFmpeg。固定版本、压缩包与文件校验值记录在 `media-runtime/ffmpeg-runtime.json`，下载后保存在 `%LOCALAPPDATA%/GK-Shot/runtimes/`。组件准备由两个宿主共用的 Rust 模块完成，不需要管理员权限或用户手动配置。后端仍依赖随包 Node.js，尚未完成全量 Rust 迁移。

## 许可与致谢

由 [GuoKe](https://github.com/GuoKe416) 开发维护。主程序采用 [MITNC-1.0](LICENSE)，包含特定使用限制。第三方组件沿用各自的许可：

- 录屏编辑器基于 [OpenScreen 2.5.0](https://github.com/getopenscreen/openscreen/tree/v2.5.0)（MIT）。原始许可、第三方声明和构建校验信息位于发行包的 `studio/resources/`。
- 离线识字使用 RapidOCR、PP-OCRv4 检测与 PP-OCRv5 识别。详见 [组件来源](assets/ocr/THIRD-PARTY.md) 与 [许可文件](assets/ocr/licenses/)。

## 支持 GK-Shot

如果 GK-Shot 让你的工作更轻松，欢迎请开发者喝杯咖啡。感谢你的支持！

<div align="center">
  <table>
    <tr><th>微信打赏</th><th>支付宝打赏</th></tr>
    <tr>
      <td align="center"><img src="assets/support-wechat.jpg" height="220" alt="微信打赏码"></td>
      <td align="center"><img src="assets/support-alipay.jpg" height="220" alt="支付宝打赏码"></td>
    </tr>
  </table>
</div>

## Star 趋势

<a href="https://www.star-history.com/#GuoKe416/GK-Shot&amp;Date">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=GuoKe416/GK-Shot&amp;type=Date&amp;theme=dark&amp;v=0.3.1-20261224">
    <img alt="GK-Shot 在 GitHub 上的累计 Star 数量随时间变化的曲线" src="https://api.star-history.com/svg?repos=GuoKe416/GK-Shot&amp;type=Date&amp;v=0.3.1-20261224" width="100%">
  </picture>
</a>
