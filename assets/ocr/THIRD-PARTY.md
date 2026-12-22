# 本地 OCR 组件

此目录随 GK-Shot 分发，请保持目录结构完整。

- RapidOCR-json v0.2.0 发布包（内部控制台版本号为 v1.1.0），hiroi-sora，MIT。
- RapidOcrOnnx / RapidAI，许可原文见 licenses/RapidOcrOnnx-LICENSE.txt。
- PP-OCRv4 检测与识别模型、PP-OCRv2 方向模型及中文字典，PaddleOCR / PaddlePaddle，Apache-2.0。
- 运行时相关组件：ONNX Runtime（MIT）、OpenCV（Apache-2.0）。原始许可见 licenses。

来源：https://github.com/hiroi-sora/RapidOCR-json/releases/tag/v0.2.0

上游发布包 RapidOCR-json_v0.2.0.7z 的 SHA-256：
7ad9b283d03436c6cd0296723188699299cb4e5cf9140b410c59543aa5793c40

仅包含中英文识别所需模型。GK-Shot 的图片和识别结果均在本机处理。
