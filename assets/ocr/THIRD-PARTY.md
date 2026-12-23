# 本地 OCR 组件

此目录随 GK-Shot 分发，请保持目录结构完整。

- RapidOCR-json v0.2.0 发布包（内部控制台版本号为 v1.1.0），hiroi-sora，MIT。
- RapidOcrOnnx / RapidAI，许可原文见 licenses/RapidOcrOnnx-LICENSE.txt。
- PP-OCRv4 检测模型、PP-OCRv5 多语言识别模型、PP-OCRv2 方向模型及字典，PaddleOCR / PaddlePaddle，Apache-2.0。
- 运行时相关组件：ONNX Runtime（MIT）、OpenCV（Apache-2.0）。原始许可见 licenses。

来源：https://github.com/hiroi-sora/RapidOCR-json/releases/tag/v0.2.0

上游发布包 RapidOCR-json_v0.2.0.7z 的 SHA-256：
7ad9b283d03436c6cd0296723188699299cb4e5cf9140b410c59543aa5793c40

覆盖简体中文、繁體中文、英语、日语、韩语、法语、德语、西班牙语、葡萄牙语、意大利语和俄语。中、繁、英、日共用综合模型；法、德、西、葡、意共用拉丁语系模型；韩语与俄语使用对应模型。

PP-OCRv5 模型和字典来自 RapidAI/RapidOCR 的官方 ModelScope 模型仓库，下载地址、原文件 SHA-256 与兼容处理后的 SHA-256 记录在 tools/ocr-extra-models.json。模型的 ONNX IR 声明由 10 调整为 8，以适配内置运行时；图结构、权重与字典不变。构建脚本校验处理前后的摘要。GK-Shot 的图片和识别结果均在本机处理。
