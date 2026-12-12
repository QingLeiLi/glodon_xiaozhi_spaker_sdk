# RK3308 官方 BSP 固件

以下载的 Rockchip RK3308 RKR8 参考包建立独立基准，作为现有家庭 MCP/MA 系统的补充音响。完整固件由 GitHub Actions 的 Ubuntu 22.04 构建，本地只做来源审查、板级适配和必要检查。

## 常用命令

SDK 仓库 `official-bsp` 工作目录：

```sh
# 轻量检查，不编译 SDK：
sh build.sh firmware --check
# 根据 settings.env 生成私有设备/Wi-Fi 配置包：
sh build.sh firmware --provision
# 首次为 Actions 准备 SDK 来源分卷，不会发布文件：
sh build.sh firmware --sdk-parts /Users/lql/Downloads/audio/rk3308_linux5.10_rkr8_sdk.repo.tar.gz
```

GitHub Actions 使用现有 `firmware.yml` 工作流入口，手动运行时选择 **official-bsp** 分支。产物 `rk3308-official-xiaoai-<编号>` 包含 RKDevTool 使用的 update.img 和分区镜像；日志是单独的 artifact。源码与配置说明见下文，当前进度见 [适配状态](STATUS.md)。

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

USB 的 ADB+UAC2 由官方 usbdevice 统一管理，禁止第二个脚本抢占 UDC。ADB TCP 和网络 SSH 默认关闭，USB ADB 用于本地配置与恢复。首启未配置时不启动 Device HTTP；配置完成后使用 Bearer 令牌访问。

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

来源基准保留在本机独立目录 `/Users/lql/Downloads/audio/rk3308-official-rkr8/`，原有个人 SDK 与已验证固件保留作恢复参考。本项目只提交小型配方、来源锁和板级层，不把整个 SDK 历史放进产品仓库。

## 首次让 GitHub Actions 获取 SDK

Actions 必须能取得原包。支持两种方式。

### 方式一：同一仓库的 Release 分卷

本地先执行上面的 `--sdk-parts`。准备好的文件位于 `target/rk3308-sdk-parts/`；检查仓库可见性与来源分发要求后，由你向 **glodon_xiaozhi_spaker_sdk 仓库**执行发布：

```sh
gh release create sdk-rk3308-rkr8 /Users/lql/Downloads/xiaoai/target/rk3308-sdk-parts/rk3308-sdk.part-* \
  --repo QingLeiLi/glodon_xiaozhi_spaker_sdk \
  --title 'RK3308 reference SDK RKR8' \
  --notes 'Pinned reference SDK archive; see projects/rk3308-firmware/baseline.lock.json'
```

已准备好的分卷在 xiaoai 的 target/rk3308-sdk-parts；若在 SDK 目录重新生成则使用 SDK 自己的 target 路径。这一步会向 SDK 仓库上传 SDK；脚本没有代为发布。随后 Actions 默认从同仓库的 `sdk-rk3308-rkr8` Release 下载并重新校验合并后的归档。也可在 GitHub Releases 页面创建 sdk-rk3308-rkr8 标签并上传分卷。私有仓库使用工作流自身的只读 GITHUB_TOKEN，无需把个人 PAT 写进代码。

### 方式二：可下载的 HTTPS 地址

仓库 Actions secret `RK3308_SDK_URLS` 可填单个完整归档的 HTTPS 直链，或按顺序每行填写一个分卷地址。仅公开地址可填写手动运行参数 `sdk_url`；带签名/鉴权的地址放 secret。下载器不回显私有 URL，最终归档必须匹配锁定 SHA256。

SDK 源码原包约 9 GiB。工作流仅缓存 Buildroot 下载目录，按实际内容变化保存快照，失败也可保留已完成下载；不缓存整个 SDK、输出目录或私有配置。

## 构建、审查与发布门槛

1. 检查来源锁、兼容 Loader 哈希、分区边界和脚本语法。
2. 校验原包后安全解包，按锁导出原始组件，释放 runner 中间下载/仓库占用。
3. 用固定 Rust/Zig 路线交叉编译共用 Device，检查 ARM64 静态 ELF。
4. 应用独立板级 DTS、精简配置和系统 overlay；修正原包中已过时的顶层 envsetup 链接。
5. 调用官方 `./build.sh rk3308:xiaoai_defconfig` 与 `./build.sh all`。
6. 审查最终 rootfs：排除个人应用与固定凭据、保留双 USB 功能、检查内存日志挂载和 userdata journal。
7. 检查所有 package-file 引用的镜像、可选 misc、固定分区容量；输出来源记录和校验和。

串口 printk/oops 诊断保留。首版关闭显示、DDR 动态调频及不使用的音频后台，先保证已知板级链路。构建成功和整机成功分别记录；首个云构建仍需实际运行。

## 刷机与首次配置

先完成云构建并下载 firmware artifact，RKDevTool 使用 update.img；MiniLoaderAll.bin 使用 DDR1.30 兼容输入。分区起点和镜像校验见 artifact 中的 parameter.txt、package-file 与 SHA256SUMS.txt。完整 update.img 包含 userdata 镜像，刷入后需重新下发配置；本轮不对原始全 Flash 备份做改动。

SDK 根目录 `settings.env` 中填写，或 `--provision --settings /Users/lql/Downloads/xiaoai/settings.env` 复用现有项目配置：

```dotenv
RK3308_DEVICE_HOST=xiaozhi.lan
RK3308_DEVICE_TOKEN=
RK3308_WIFI_SSID=你的WiFi名称
RK3308_WIFI_PASSWORD=你的WiFi密码
```

令牌留空复用 XIAOAI_DEVICE_TOKEN，也可填独立令牌；不会进入 Git 或云构建。Wi-Fi 参数留空时只生成 Device 配置，保留设备已有网络配置。

```sh
sh build.sh firmware --provision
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
