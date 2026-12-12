# 源码复用与适配记录

## 固定来源

用户提供的完整克隆位于 `repositories/`，仅用作开发对照，不作为交付构建依赖。交付包含 `upstream/` 中的原始文件及 `manifest.json`，记录原路径、commit、URL 和 SHA-256：

- OwnDing/open-xiaoai：`58089a43f864a1c35082819b007572794a2a9f6c`。
- stevenjoezhang/xiaoai-agent：`9be04e56c329cb83ad5169e9e06794e8d7097a0e`。

最初因 Git 代理不可达曾从源码页面读取部分文件；完整克隆到位后，`upstream/` 中相关文件已全部替换为固定 commit 的实际文件。构建前运行 `scripts/verify-upstream.py` 校验快照。

## 已复用代码

| 项目文件 | 原文件 | 适配 |
|---|---|---|
| src/device.rs | xiaoai-agent/src/device.rs | 保留控制方法和 shell-words 参数转义；LED 和 abort 不再吞错误 |
| src/config.rs DeviceConfig | xiaoai-agent/src/config.rs DeviceConfig | 抽取设备配置及原默认值，追加序列化/严格字段校验 |
| src/shell.rs | xiaoai-agent/src/shell.rs | 保留 /bin/sh -c；追加输出上限、进程组和取消清理 |
| src/audio/play.rs | open-xiaoai services/audio/play.rs | 保留 aplay 参数、队列和生命周期；追加 kill_on_drop、写失败传播、入队超时与退出检查 |
| src/audio/config.rs | open-xiaoai services/audio/config.rs | 保留字段；默认 pcm 改为 default，严格拒绝未知字段 |
| src/speaker.rs | open-xiaoai services/speaker.rs | 原远程 run_shell RPC 改为本地执行；动态文本改 JSON 编码和 shell 引用；成功码兼容空白 |
| src/monitor.rs | open-xiaoai services/monitor/playing.rs | 保留状态映射与变更通知；轮询由 10ms 改为 500ms，增加 2s 命令超时和不可用通知 |
| scripts/build-rust.sh | xiaoai-agent build-agent.yml | 沿用 Rust 1.96.0、zigbuild 与 .2.25；追加来源校验、ELF 核验和交付打包 |

HTTP/UDS 路由、批量调度、异步操作表和 CLI 是本项目新增的封装层，不替换固件驱动或重新实现播放器。

## 音频客户端复用

`projects/xiaoai-audio-client` 的新增来源也固定在同样两个 commit，快照清单扩展为 21 个文件。

| 项目文件 | 上游来源 | 保留与必要适配 |
|---|---|---|
| src/speech.rs | xiaoai-agent speech.rs | 保留 protobuf 字段、注册、控制、轮次状态机；输入队列改 32，原生发送限时 1s，添加旧 socket 所有权检查与 inode 清理保护；测试可使用 Unix datagram pair |
| projects/xiaoai-audio-client/native.sh | xiaoai-agent start-agent.sh | 保留接管/保护/恢复/watchdog 顺序；更名及 JSON 配置，日志移到 /tmp，增加设备状态预检、旧 agent 拒绝和 PID 路径核对；restart 先预检再切换，保护丢失先停 pns；切换前记录恢复标记，信号中止时退出并释放锁 |
| src/relay.rs request_followup_capture | xiaoai-agent main.rs 同名函数 | 保留 segmented continue 后通过 pnshelper 开麦的流程 |
| src/connect/data.rs | open-xiaoai connect/data.rs | 保留消息封装、OXS1 与旧 JSON 解码；使用已有 rand 生成同样的 UUID v4 字符串 |
| src/connect/message.rs | open-xiaoai connect/message.rs | 保留心跳、空闲/发送超时、控制优先级与实时丢旧帧；增加与 PCM 同序且不可丢弃的结束标记队列项；TLS 连接枚举使用 Box 减少大小 |
| src/connect/rpc.rs | open-xiaoai connect/rpc.rs | 保留分发与响应；修正 pending 登记在发送之前，避免快速响应丢失 |
| src/connect/handler.rs | open-xiaoai connect/handler.rs | 保留 handler 分发，日志不打印完整请求内容 |
| src/utils/task.rs | open-xiaoai utils/task.rs | 保留任务生命周期管理 |
| src/connect/transport.rs | open-xiaoai bin/client.rs connect/retry | 保留连接时限、1/2/5s 重试和 TCP 缓冲，增加 URL 解析、ws/wss、Bearer、消息上限与 IPv4/IPv6 回退 |

`relay.rs` 的胶水层负责把原生事件接到传输、管理 capture/session、分帧、过期请求与断线清理，不负责模型或 ASR。结束事件必须与音频同序，不能直接沿用控制消息优先队列，否则会越过尚未发送的 PCM。

客户端依赖 xiaoai-device 的本地调用库和受管理 Shell runner 进行预检及必要的 pnshelper 调用，不初始化设备后端或播放器。输出仍由独立设备服务管理。

## 保持及必要差异

- 原生 TTS 保留 `/usr/sbin/tts_play.sh --notify-pns {text}`。当前设备若不支持该参数，通过受信任配置覆盖，不改固件。
- 备份静态检查确认原厂 TTS 会把参数直接拼入 JSON；NativeBackend 为双引号、换行、反斜杠和开头的 `-` 追加 JSON 内容编码，仍沿用 Device 的 Shell 引用。相关结论独立记录到 stock-firmware-findings.md。
- 原 URL 模板后台启动 miplayer，无法追踪完成和超时。服务默认改为前台 `exec miplayer`；接口可将整个操作放入异步任务。
- 用户实机播放提示音时混入疑似原厂有声书：默认文件启动先 mphelper pause；恢复时有 miplayer 就仅 CONT，不再同时 mphelper play。没有 miplayer 才保留原厂恢复路径。启动时仅适配旧默认模板，保留其他自定义命令，避免保留 device.json 的更新仍使用旧行为。
- 原 stop 模板前追加 miplayer 的 CONT，避免被 pause 的 STOP 状态进程无法响应 TERM。
- duck/unduck 保留 amixer mysoftvol 通道与目标值语义，但恢复状态改为内存、串行保护、幂等；显式设置音量优先于旧恢复值。原模板仍留在 DeviceConfig 供对照，统一 volume 接口使用受管理实现。
- volume 默认主音量使用备份中已确认的 mphelper volume_get/volume_set；显式 playback 通道与 duck 使用上游 mysoftvol，不混淆两个控制项。
- 全局声音停止保留设备命令行为，不以重启 mico_aivs_lab 作为普通打断手段。SpeakerManager 中的启动槽写入与 mico 重启函数没有通过 HTTP 暴露。
- native_voice 能力可以通过 profile 关闭，为后续 speech.usock 接管保留资源边界。
- 2026-11-10 用户实测发现麦克风开关方向错误。核对备份原厂 /etc/init.d/pns 后，修正上游 speaker.rs 的反向映射：mic_on 发送 src=3/event=8（service_unmute），mic_off 发送 src=3/event=7（service_mute）；其余 ubus 路径保持复用。

## 依赖与许可证

`httpdate` 是 Hyper server 的依赖。初始本机缓存缺失、网络不可用，因此 vendor 中保存上游 1.0.3 库代码及 Apache-2.0 许可证，Cargo 使用本地 patch。未自行实现 HTTP 日期解析。其 Cargo.toml 移除了 benchmark/dev-only 依赖及缺失 README 引用，仅构建库。

LGPL/MIT 来源和源码随交付附带，见 NOTICE.md、LICENSES/ 和原始 LICENSE 文件。源代码包不包含用户固件、SSH 配置、API Key 或整个外部仓库克隆。
