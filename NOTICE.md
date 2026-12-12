# 来源与许可证

本项目 Rust 子项目按 LGPL-3.0-or-later 分发，并附源码及构建脚本。

- stevenjoezhang/xiaoai-agent：LGPL-3.0-or-later。复用 Device、命令配置、Shell 执行框架、speech.usock 协议、follow-up 开麦及接管/恢复启动器。原始许可证在 `upstream/xiaoai-agent/LICENSE`。
- OwnDing/open-xiaoai：MIT，Copyright (c) 2024 Del Wang。复用 AudioPlayer、AudioConfig、SpeakerManager、PlayingMonitor，以及音频客户端的通信、帧、RPC、任务管理和连接重试。原始许可证在 `upstream/open-xiaoai/LICENSE`。
- httpdate 1.0.3：Pyfisch，MIT OR Apache-2.0，本交付选择 Apache-2.0。由于初始网络环境缺少该依赖缓存，保存上游库源码到 vendor/httpdate，并附 Apache-2.0 许可证；未重写日期算法。

LGPL-3.0 与 GPL-3.0 正文位于 `LICENSES/`。Cargo 依赖保留各自许可证。源码归属、固定 commit 及原文件哈希参见 `upstream/manifest.json`，适配差异参见 `docs/upstream-reuse.md`。
