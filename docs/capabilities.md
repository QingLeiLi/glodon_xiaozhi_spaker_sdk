# 设备能力清单

通过 `device.capabilities` 获取实际操作、参数 JSON Schema、可用性和不可用原因。用户已在当前 OH2P 验证部分能力，具体范围见 validation.md 与 stock-firmware-findings.md，其他场景保留待测。可用性探测主要检查命令是否存在，不证明固件内部 ubus 方法、所有灯效编号或混音通道均兼容。

| capability | action | 来源及行为 |
|---|---|---|
| device | info | 版本、架构、系统文件；无法获取字段返回 null |
| device | capabilities | 所有已实现操作及参数 Schema |
| device | diagnose | 系统命令与 socket 存在性；只读 |
| device | boot | open-xiaoai 的 fw_env 启动槽查询；不暴露写入启动槽 |
| volume | get/set | 默认 master，复用原厂 mphelper；channel:playback 使用上游 amixer mysoftvol；0..100 |
| volume | adjust | 主音量实时读改写的原子操作；delta 为 -10..-1 或 1..10，结果限制到 0..100；不调整 playback 混音通道 |
| volume | duck/unduck | 同一通道临时压低至不高于 25%，恢复值保存在内存 |
| speech | speak | xiaoai-agent Device::speak / tts_play.sh |
| playback | play | xiaoai-agent Device::play_url / miplayer；URL 或绝对文件路径 |
| playback | pause/resume/stop | 复用 xiaoai-agent 原有控制脚本；stop 停止设备输出 |
| playback | status | open-xiaoai SpeakerManager::get_play_status / mphelper mute_stat |
| led | show/hide | xiaoai-agent show_led/shut_led；预设编号 1..255，show 暂不接受需 RGB 参数的 8 |
| microphone | get/set | open-xiaoai 的 mute 标记及 pnshelper 事件 7/8 |
| native_voice | wake | open-xiaoai 原生唤醒/结束控制 |
| native_voice | ask | open-xiaoai mibrain ai_service；会触发原生云端指令 |
| pcm | start/write/stop | open-xiaoai AudioPlayer / aplay |
| operation | get | 本服务异步操作查询 |

音量默认使用原厂主音量接口；显式 `channel:playback` 控制 mysoftvol。两者的实时关联仍需验证。duck 只调整 playback 通道，重复调用不会覆盖原恢复值；duck 期间显式设置 playback 音量会更新恢复目标。恢复值重启后丢失，意外退出不能保证自动恢复音量。

新版 master.set 在调用原厂接口后读回逻辑音量；不一致则失败且不重试。logical_volume_verified=true 不代表两路 mixer 或实际响度已验证，state_verified/mixer_state_verified 仍为 false。对话期间的正常降音由网关对 music PCM 的租约增益实现，默认不调用这里的 volume.duck，因此不要把旧 mysoftvol duck 的 25% 与 MA_DUCK_GAIN=0.30 视为同一刻度。

PCM、TTS 和 miplayer 播放由服务的输出锁互斥；冲突返回 RESOURCE_BUSY。暂停、恢复、停止不等待该输出锁，停止可以打断长播报。当前停止是设备级操作，不支持播放 ID 定向停止；上游脚本中的 killall 也可能影响其他程序启动的同名播放器。系统自身的播放不受本服务输出锁约束。

原生 pause/resume 模板为兼容固件包含 `|| true`，接口返回会明确 `state_verified:false`。需要实际状态时调用 playback.status；该查询不覆盖全部独立音频通道。TTS/miplayer 返回 process_exit，不将其冒充为已确认的听觉完成事件。

文件/URL 播放默认先暂停原厂播放器；resume 在存在 miplayer 进程时仅恢复该进程，避免同时恢复原厂暂停内容。没有 miplayer 时仍允许恢复原厂播放器。已知旧默认模板会在服务启动时自动适配；用户自定义模板保持原样，实际配置文件不自动重写。此策略不是服务端播放租约，外部程序仍可能改变音箱输出。

`native_voice_control_enabled:false` 会禁用 native_voice 操作，避免原生问答/唤醒命令与 socket 轮次控制冲突。microphone.get/set 仍属于设备硬件能力，不会开启第二个采集者；音频客户端应处理原生前端随之产生的取消或无输入超时。实际麦克风开关效果仍需实机验证。

OH2P 的麦克风事件以原厂 `/etc/init.d/pns` 为准：src=3/event=7 静音、event=8 解除静音。2026-11-10 实测发现上游 mic_on/mic_off 映射相反，已修正；修复后的实机开关仍需复测。

以下能力明确保留为不可用，不能仅凭产品型号宣称支持：

- 设备 HTTP 的 speech_frontend 桥接：尚未实现；原生 speech.usock 接管由独立 xiaoai-audio-client 提供，验收见 device-acceptance.md。
- 红外发射：需核查本机接口、已有配对设备及码库。
- 蓝牙管理：需核查本机服务接口；不重启或接管蓝牙网关。
- 按键事件、指令日志、完整播放完成事件：先验证固件事件来源；当前事件不包含这些未验证来源。
- AirPlay 接收：上游是独立软件协议服务，后续按需封装，首版未引入。

云端家居控制、ASR、模型对话、记忆、定时任务等属于外部 Agent 范围，不作为音箱硬件驱动移入本服务。
