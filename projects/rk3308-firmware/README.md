# RK3308 官方 BSP 固件

以下载的 Rockchip RK3308 RKR8 参考包建立独立基准，作为现有家庭 MCP/MA 系统的补充音响。完整固件由 GitHub Actions 的 Ubuntu 22.04 构建，本地只做来源审查、板级适配和必要检查。

## 常用命令

SDK 仓库 `master` 工作目录：

```sh
# 轻量检查，不编译 SDK：
sh projects/rk3308-firmware/build.sh --check
# 根据 settings.env 生成私有设备/Wi-Fi 配置包：
sh projects/rk3308-firmware/build.sh --provision
```

GitHub Actions 使用现有 `firmware.yml` 工作流入口，手动运行时选择 **master** 分支。产物 `rk3308-official-xiaoai-<编号>` 包含 RKDevTool 使用的 update.img 和分区镜像；日志是单独的 artifact。源码与配置说明见下文，当前进度见 [适配状态](STATUS.md)。

## 系统布局与 MA/MCP

```text
MA → 飞牛现有 Sendspin 桥接 → Device HTTP → ALSA → RK3308 扬声器
                    ↑
               家庭 MCP 网关
```

固件直接安装复用的 Rust Device 服务，不包含个人 SDK 的 speaker_app、WebUI、DLNA、云端配置或唤醒模型。NAS 上的 MCP/MA 架构沿用现有部署；当前小爱音响和新增的小智音响使用独立的 device/bridge id。

| 位置 | 内容 |
|---|---|
| `/usr/lib/xiaoai/device/` | 随只读固件安装的 ARM64 静态二进制、启动脚本、私有 ALSA 配置 |
| `/userdata/xiaoai/device/device.json` | 持久 Device 配置与令牌 |
| `/userdata/xiaoai/network/wpa_supplicant.conf` | 持久 Wi-Fi 配置 |
| `/tmp/xiaoai/device/` | Unix socket、PID、受限轮换日志 |
| `/tmp/xiaoai/network/` | WPA/DHCP 运行态 |
| `/etc/xiaoai-build.json` | 固件基准和应用二进制的来源标识 |

根文件系统用 SquashFS。userdata 使用带日志的 ext4，初始镜像 16 MiB；物理分区仍为原先布局的剩余空间，固件发布前检查 journal。配置写入频率低，服务日志全部留在内存中。沿用已验证的分区起点，rootfs 40 MiB、oem 16 MiB，无 recovery 分区；保留 RKDevTool Maskrom/Loader 和 USB ADB 恢复。

USB 的 ADB+UAC2 由官方 usbdevice 统一管理。通过 USB ADB 设置 SSH 密码或导入各服务的公钥后，SSH（22）和网络 ADB（5555）可独立从局域网直连，无需 SSH 隧道。首启未配置时不启动 Device HTTP；配置完成后使用 Bearer 令牌访问。

## 启用 SSH 与网络 ADB

默认镜像将 `board/userdata-ssh` 中的密码哈希和 OpenSSH 公钥放入 `/userdata/xiaoai/ssh`。设备联网后可直接使用 `ssh root@小智IP` 登录。要修改密码或公钥，可先用 USB ADB 连接。以下示例在 Windows PowerShell 的 platform-tools 目录执行。SSH 支持密码和 OpenSSH 公钥。运行 `adb.exe devices` 会启动本机 ADB 服务并准备客户端密钥。

设置 root 的 SSH 密码时，在电脑上执行 `adb.exe shell -t xiaoai-ssh-password`，按提示输入两次自选密码。脚本只将密码哈希写到 `/userdata/xiaoai/ssh/root-password`，随后重启 SSH。此后用 `ssh root@小智IP` 登录。运行 `adb.exe shell xiaoai-ssh-password disable` 可关闭密码登录。

如果使用 SSH 公钥，使用已有的 `id_ed25519.pub`，或先用 `ssh-keygen -t ed25519` 创建。

```powershell
.\adb.exe shell "umask 077; mkdir -p /userdata/xiaoai/ssh"
.\adb.exe push "$env:USERPROFILE\.ssh\id_ed25519.pub" /tmp/xiaoai-ssh.pub
.\adb.exe shell "umask 077; cp /tmp/xiaoai-ssh.pub /userdata/xiaoai/ssh/authorized_keys && chmod 600 /userdata/xiaoai/ssh/authorized_keys && sh /etc/init.d/S50dropbear restart"
ssh root@小智IP
```

确认 SSH 登录后，再启用网络 ADB：

```powershell
.\adb.exe shell "umask 077; mkdir -p /userdata/xiaoai/adb"
.\adb.exe push "$env:USERPROFILE\.android\adbkey.pub" /tmp/xiaoai-adb.pub
.\adb.exe shell "umask 077; cp /tmp/xiaoai-adb.pub /userdata/xiaoai/adb/adb_keys && chmod 600 /userdata/xiaoai/adb/adb_keys"
.\adb.exe reboot
# 小智联网后执行，将地址换成小智的实际 IP。
.\adb.exe connect 小智IP:5555
.\adb.exe -s 小智IP:5555 shell
```

两份文件可各放多行公钥，每行一把，所有网络可达且持有对应私钥的电脑都能连接。SSH 主机密钥和两份公钥清单保存在 `/userdata/xiaoai`，重启不会重置。配置过密码后，SSH 同时接受密码和已录入的公钥。网络 ADB 使用同一支 BSP 守护进程，启用后 USB ADB 也验证这份 ADB 公钥清单。首次配置后请在拔线前分别验证 USB ADB 和网络 ADB。ADB 私钥保留在控制电脑上。

Wi‑Fi 连接失败且没有其他 IP 通路时，用 USB ADB 修复 Wi‑Fi，例如重新上传 `/userdata/xiaoai/network/wpa_supplicant.conf`，再运行 `sh /etc/init.d/S42xiaoai-network restart`。系统无法启动时使用 RKDevTool 的 Loader 或 MaskROM 恢复。要关闭 SSH，移除其公钥清单并禁用密码。要关闭网络 ADB，移除 ADB 公钥清单并重启设备。

## SDK 的来源与锁定

- 原包：`rk3308_linux5.10_rkr8_sdk.repo.tar.gz`
- SHA256：`46f5ef1a682c1f27a676f0167e57f5e003ced4993d20405881d873a9ecdcdf04`
- 下载参考：[Radxa RK3308 Buildroot 文档](https://docs.radxa.com/en/rockpi/rockpis0/other-os/buildroot)
- 实际选中的清单：`rk3308_linux5.10_release_v1.5.0_20240620.xml`
- 内核清单项：`linux-5.10-gen-rkr8.1`，内核版本 **5.10.209**。
- [baseline.lock.json](baseline.lock.json) 记录 47 个组件的提交、Git tree 和清单文件校验值。

包内清单仓库 HEAD 已含更新的 RKR9 记录；构建按下载包**实际选中的工作区清单**解析并锁定。导出的是锁定的 Git tree，不使用各组件当前 HEAD，不执行联网 repo sync，不继承个人 SDK 的根文件系统。

当前可追溯范围包括下载来源、原包校验、组件 Git tree、板级层和应用二进制。原包未提供可验证的厂商数字签名；硬件 Secure Boot、熔丝和防回滚尚未启用或验收。Rockchip 闭源 DDR、USBplug、FlashBoot 与 NAND FTL 仍是 BSP 的必要组成。

板级参考和闭源兼容输入见 [board/provenance.json](board/provenance.json)。DDR1.30 与原始 Flash 备份一致，USBplug1.27 已经用户验证 RAM 下载；这两份文件也已与新参考包保留的官方 rkbin 历史 Git 对象逐字节比对。不得自动改回新包默认的 DDR2.08。

来源基准保留在本机独立目录 `/Users/lql/Downloads/audio/rk3308-official-rkr8/`，原有个人 SDK 与已验证固件保留作恢复参考。SDK master 已直接纳入该原包所选 47 个组件的完整文件树，保留模式、符号链接和大小写；不引入 .repo 的历史数据库。超过 GitHub 文件上限的 PinDebug 工具通过 Git LFS 存储。

## GitHub Actions 构建来源

直接 checkout 本仓库 master（含 Git LFS），编译仓库内固定的官方源码；不再下载 SDK 原包，也不需要 Release 分卷或 RK3308_SDK_URLS。源代码导入记录见根目录 .xiaoai-baseline.json，原始组件提交见 baseline.lock.json。offline import-sdk.py、baseline.py、materialize.py 仅用于重新审查原归档，不参与正常构建。

工作流只缓存 Buildroot 下载目录 buildroot/dl，不缓存完整 SDK 和构建输出。根目录 build.sh 是官方 SDK 入口；产品层辅助命令在 projects/rk3308-firmware/build.sh。在 xiaoai 仓库仍可使用 sh build.sh firmware 转发这些命令。

官方 RTOS 部分提交含 CRLF，但自身属性要求 LF；适配提交仅追加禁用自动换行转换的属性，保留原始源码字节，避免检出后出现伪修改。

源码中存在 37 组仅大小写不同的文件名，完整检出需要大小写敏感文件系统；Linux Actions 正常检出。本机 macOS 已将唯一 SDK 仓库迁入大小写敏感 APFS 磁盘映像，挂载路径保持 /Users/lql/Downloads/audio/glodon_xiaozhi_spaker_sdk，全部 77 个文件完整检出并逐个核对 Git 对象。不再使用第二个 worktree 或跳过大小写冲突文件。重启后在 xiaoai 执行 sh scripts/mount-sdk.sh，或通过 sh build.sh firmware 自动挂载。

## 构建主机兼容修补

Ubuntu 22.04 主机安装独立的 python2 包，供官方 U-Boot 的 PYTHON=python2 使用；现有 Python 3 工具入口保持独立。主机准备阶段执行官方 check-loader.sh，依赖缺失在编译前失败。

官方 build.sh 的 run_hooks 原先在 if ! 命令 后读取退出码，失败会被记为 0；这里仅修正该条件分支并保留原始失败码。回归测试模拟 Loader 失败并通过 tee 写日志，确认退出码传出且不会执行后续 rootfs 审查。镜像仍由官方构建入口产生。

## 构建、审查与发布门槛

1. 检查来源锁、兼容 Loader 哈希、分区边界和脚本语法。
2. checkout 仓库内完整 SDK（含 LFS），核对导入记录与锁定基准。
3. 用固定 Rust/Zig 路线交叉编译共用 Device，检查 ARM64 静态 ELF。
4. 应用独立板级 DTS、精简配置和系统 overlay；修正原包中已过时的顶层 envsetup 链接。
5. 调用官方 `./build.sh rk3308:xiaoai_defconfig` 与 `./build.sh all`。
6. 审查最终 rootfs：排除个人应用与固定凭据、保留双 USB 功能、检查内存日志挂载和 userdata journal。
7. 检查所有 package-file 引用的镜像、可选 misc、固定分区容量；输出来源记录和校验和。

串口 printk/oops 诊断保留。首版关闭显示、DDR 动态调频及不使用的音频后台，先保证已知板级链路。构建成功和整机成功分别记录；首个云构建仍需实际运行。

## 刷机与首次配置

先完成云构建并下载 firmware artifact，RKDevTool 使用 update.img；MiniLoaderAll.bin 使用 DDR1.30 兼容输入。分区起点和镜像校验见 artifact 中的 parameter.txt、package-file 与 SHA256SUMS.txt。完整 update.img 包含 userdata 镜像。构建时读取本项目的 `board/userdata.env`，将 Wi-Fi 和 Device 配置写入 `/userdata/xiaoai`。刷机后系统使用这份配置联网并启动 Device。源码和镜像都包含家庭网络配置和 Device 令牌，供家庭设备使用。

在本地 Linux 固件构建中，可向 `tools/prepare.py` 传入 `--userdata-settings /path/to/settings.env` 实现同样的预置。

SDK 根目录 `settings.env` 中填写，或 `--provision --settings /Users/lql/Downloads/xiaoai/settings.env` 复用现有项目配置：

```dotenv
RK3308_DEVICE_HOST=xiaozhi.lan
RK3308_DEVICE_TOKEN=
RK3308_WIFI_SSID=你的WiFi名称
RK3308_WIFI_PASSWORD=你的WiFi密码
```

令牌留空复用 XIAOAI_DEVICE_TOKEN，也可填独立令牌；不会进入 Git 或云构建。Wi-Fi 参数留空时只生成 Device 配置，保留设备已有网络配置。

```sh
sh projects/rk3308-firmware/build.sh --provision
adb shell mkdir -p /userdata/xiaoai
adb push dist/rk3308-provision/. /userdata/xiaoai/
adb shell sh /userdata/xiaoai/apply.sh
```

Windows 使用 adb.exe。新固件按官方 usbdevice 枚举 USB 复合设备，ADB 接口和 UAC2 接口使用各自驱动；网络 ADB 不作为恢复前提。

```sh
# ADB shell 内：
sh /etc/init.d/S80xiaoai-device status
sh /etc/init.d/S80xiaoai-device capabilities
sh /etc/init.d/S80xiaoai-device logs
ip addr show wlan0
cat /proc/asound/cards
```

之后在 xiaoai 仓库执行 `sh build.sh gateway`，按原有飞牛 GUI Compose 更新网关。MA 新播放器名“小智音响”，bridge id `xiaozhi-ma`、device id `xiaozhi`。完成 MA 播放器添加后，依次验证短音频、音量、暂停恢复、拖动进度和长时间播放。现有 Agent 默认仍面向客厅小爱，麦克风/唤醒接入另行适配。

详细 MA 链路与独立 Device 测试见 [RK3308 接入 MA](../../docs/rk3308-ma.md)。

## 物理按键

RK3308 profile 默认启用按名称发现的 `gpio-keys`，不依赖 event0/event1 的固定编号：

- 音量加减在 Device 本地原子地调整 master，每次 5%，读取实时值并限制在 0..100；MA 硬件音量模式同步读取，离线仍能调本地音量。
- 播放/暂停短按通过 Device SSE → 网关 → 现有 Sendspin controller；MA 保存并恢复真实队列位置。长按、组合键与重复释放不触发播放。
- 网关只为声明 button_events 的 Device 订阅实时事件；旧小爱按键继续沿用 Audio Client。
- 事件携带进程 epoch 和单调时钟，网关校准后丢弃陈旧/上次进程的按键；不从 MCP 历史缓存补执行，不自动重试播放命令。
- MA 状态尚未变化时短暂忽略重复切换，避免连按重复发 pause。正常暂停/恢复沿用现有音量渐变。

Device 日志含 `physical button input ready`。网关日志用 buttonId/operationId 关联 `button.requested`、`button.accepted`、`button.failed`；accepted 表示命令已交给 Sendspin，不等同于已听到播放。

若按键无反应，先执行 `sh /etc/init.d/S80xiaoai-device doctor` 查看 input_devices，再核对 profile 的 input_name。MCP/MA 实机按键、蓝牙控制器及 USB UAC2 实际音频仍需验收；当前未启用 USB 音频到板载扬声器的直通服务。
