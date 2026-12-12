# 适配进度

2026-12-12：目标 active，固件构建交给 GitHub Actions。

| 项目 | 当前证据 | 尚需完成 |
|---|---|---|
| SDK 基准 | 原包 SHA256 已核验；47 组件提交/tree 已解析；实际选中 RKR8，内核 5.10.209 | 厂商签名未提供 |
| 官方源码导出 | 本地已导出内核、Buildroot、设备脚本、rkbin、Wi-Fi/ALSA 参考源；独立于原个人 SDK | 完整 Linux 云构建 |
| Loader | DDR1.30/USBplug1.27 已匹配官方历史对象和先前实机证据 | 新固件重新刷写与冷启动 |
| 板级层 | DTS、IO 电压域、FTL/分区、RTL8723DS、USB ADB+UAC2、按键定义已分离 | 新内核硬件验收 |
| Device | ARM64 静态 ELF 已构建；现有接口/PCM/音量复用；只读固件支持独立持久配置路径 | 板载 ALSA 与功放实际出声 |
| MCP/MA | 独立小智 device/bridge 可生成；沿用现有 Sendspin 网关 | 新固件长播、进度与恢复验收 |
| 存储/凭据 | 只读程序、userdata 配置、RAM 日志；私有本地配置包；userdata ext4 journal 检查已加 | 断电恢复与日志压力验证 |
| 云构建 | 工作流、分卷/HTTPS 源获取、缓存、rootfs/镜像发布门槛已实现 | 用户发布 SDK 来源并 push 后首跑 |
| 物理按键 | evdev→Device 本地主音量、SSE→Sendspin 控制已实现；去重、过期和跨进程保护有针对性测试 | GPIO 键实际命名、按键和 MA 实机验收 |
| 收音/对话 | 当前固件没有接管麦克风或启动语音模型 | 新板前端、AEC/VAD/唤醒方案与音频转发适配 |

本地核查只覆盖来源、结构与脚本。任何未执行的云构建、刷机、发声和长期稳定性验证均不标为通过。

补充：按官方 wifibt 启动依赖加入 hciconfig 工具，关闭 BlueALSA；蓝牙控制器尚未实测。USB ADB+UAC2 的新镜像枚举与 UAC2 实际音频路径均待验收，尚无 USB→板载扬声器的直通服务。

系统源码入口已移至现有 SDK 仓库 official-bsp 分支，Device 源码由 xiaoai f946936 快照复用，依赖版本与原锁一致。master 继续保留恢复参考。
