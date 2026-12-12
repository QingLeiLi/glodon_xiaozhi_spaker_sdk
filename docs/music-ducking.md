# 对话期间降低音乐音量

音乐继续播放，收音和语音回复期间降低背景音乐音量；连续对话等待下一句时保持低音量，退出对话后恢复。MA 的播放进度会继续前进，有声书也会继续播放。

## 快速升级

本次需要更新音响 Device、飞牛 Agent 与 MCP 网关，以及构建生成的两份 JSON 配置。Audio Client 二进制无需更新。只换服务端源码、保留旧 JSON 不会启用此功能。

在仓库根目录构建：

```sh
sh build.sh device --cross
sh build.sh agent
sh build.sh gateway
```

在飞牛 GUI 停止 Agent 和网关，再在电脑独立更新 Device（不启停 Audio）：

```sh
sh update.sh device root@192.168.31.41
```

更新入口会校验、停止、替换并启动 Device。Audio 保持原运行状态；Device 更新期间当前音乐/回复可能中断，新的对话须等服务端也完成升级后验证。

将 `dist/xiaoai-agent-stack` 的 projects、config、compose.yaml 更新到飞牛原 Compose 文件夹，保留原 data 目录（尤其网关 identity.json 和 Agent 会话）。通过 GUI 重新构建并重新创建两个容器，避免继续使用旧镜像。服务端启动后 Audio 会重新连接。

## 配置

只编辑根目录 settings.env，重新构建 Agent 和网关生成部署配置：

| 配置项 | 默认值 | 含义 |
|---|---|---|
| MA_DUCK_ON_DIALOGUE | true | 启用独立音乐和语音通道；false 回退对话期间暂停音乐的方式 |
| MA_DUCK_GAIN | 0.30 | 对话期间音乐 PCM 的线性振幅系数，非音量百分比 |
| MA_VOICE_GAIN | 1.0 | 语音回复 PCM 的线性振幅系数，不额外衰减 |
| MA_DUCK_LEASE_MS | 15000 | 降音租约有效期；Agent 每三分之一周期续期 |

两个增益分别作用于独立 ALSA softvol 通道，不用它们的简单相加推断最终电平；各通道增益仍不得超过 1，音乐降音系数上限 0.5。默认背景音乐相较旧版 0.15 提高约 6dB，语音去掉旧版 0.8 的额外约 1.94dB 衰减，不自动提高设备主音量。最终混音余量取决于原厂两个 softvol 当前值及音源峰值，需要实机听感确认，不能据此保证没有削波。

MA/机身音量仍使用原有硬件音量联动。租约超时网关会恢复背景音乐增益，旧轮次的续期和恢复请求不能覆盖新轮次。Agent 正常断线、静默退出、模型结束对话时主动恢复；网关自身停止期间不会继续发送音乐。

通过工具成功设置音量后，简短确认播完即退出续听并解除降音；保持刚设置的新音量，不恢复旧主音量。音量查询和失败的设置不会触发此退出规则。

已经部署双通道的用户，本次只需 `sh build.sh agent`、`sh build.sh gateway`，更新飞牛 projects 和 config 后重建两个容器，无需更新音响。仅修改默认配置不会覆盖自己保留的增益值；根 settings.env 的显式值优先。

已经排队的音乐最多需要一个缓冲周期才应用新增益，不保证按键或降音零延迟。队列切换和播放请求仍按原有 MA 控制处理；实体暂停键在对话时会结束对话并暂停当前音乐，不会把闲置队列意外恢复播放。

## 音响输出

复用原厂 ALSA 路由，不修改 asound.conf：音乐使用 default（mysoftvol），回复使用 notify（notifyvol），最终通过原厂 dmixer 混音输出。Device 为两个通道分别启动 aplay；停止回复只停止 voice，保留 music。共享输出锁仍拒绝受控的原厂 TTS/URL 播放与两条 PCM 通道争抢。

Device 新增 PCM stream 参数：music、voice 可以并行，旧调用默认 main。main 与具名通道互斥。start/write/stop 必须使用一致的 stream；voice 只允许 pcm=notify，music/main 只允许 pcm=default。playback.stop 仍是全局停止，包括两个 PCM 通道。

这并不保证未经 Device 控制的原厂进程不会另行发声。原厂 notify 的实际音量、双流混音和回声消除效果需要现场验收；本地模拟测试仅证明路由、数据和停止隔离正确。

## 验收

1. 先播放有声书，再唤醒：MA 进度继续走，音乐变轻。
2. 让小爱回复较长内容：回复完整，背景音乐连续、无明显失真。
3. 连续说两三轮：轮次之间不恢复大音量；结束或静默退出后恢复。
4. 音乐播放中说话，检查模型是否把背景音乐识别成你的讲话，特别留意回声。
5. 按暂停键：音乐与对话停止；再次按键恢复音乐。
6. 查看 ma_bridge 状态的 music_ducked、music_gain、named_pcm_streams，以及 Agent 的 dialogue.ended 日志。
7. 播放音乐时用语音调整音量：确认短句完整播完，随后音乐解除降音，续听结束；再次调节需重新唤醒。查询音量或设置失败时不提前退出。

如果语音仍明显偏小，分别在闲置、唤醒收音、语音回复三个阶段只读查看原厂混音器：

```sh
mphelper volume_get
amixer sget mysoftvol
amixer sget notifyvol
```

原厂进程可能在唤醒期间另行改变 mixer；静态备份无法排除叠加降音。先对照这些读数，不直接把 notifyvol 强制设成 100，也不把两个独立通道的百分比当成相同响度。

普通语音调音量明确使用 volume.set/channel=master，经原厂 mphelper → player_set_volume 执行，禁用原厂附加提示音；不以 playback 或语音增益替代。OH2P 模糊增减由工具说明要求先查当前值，再按原厂步长 4 计算。这个步长仍依赖模型遵守说明，不是新增的设备原子相对调节接口。

新版 Device 设置后立即读回原厂逻辑音量，不匹配时失败且不自动重试。返回 logical_volume_verified=true 只表示逻辑读回吻合，mixer_state_verified=false，不宣称已验证两路实际响度。工具日志现在包含 volumeChannel、targetVolume，MCP 返回有效音量时还记录 actualVolume，方便确认实际操作。不要在回复结束时重放旧音量指令覆盖用户后来按键设置。

如果混音或回声效果不佳，将 MA_DUCK_ON_DIALOGUE=false，重建并更新 Agent 和网关配置、重建容器，可回退旧方式。音响 Device 可以保留新版。

MA 将有声书拖到 0 秒却恢复书签的问题另有上游修复：[MA PR #7363](https://github.com/music-assistant/server/pull/7363)。这是 0 被当作未传入位置的行为，拖到 10 秒可用与其一致；应核对 MA 版本是否包含修复，本项目未修改 MA 镜像或把 0 偷换成别的时间。
