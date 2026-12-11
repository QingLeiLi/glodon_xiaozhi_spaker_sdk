# 小智 RK3308 云端固件构建

在 GitHub 仓库打开 **Actions → Build Xiaozhi RK3308 firmware → Run workflow**，选择 `master` 即可。首次推送本工作流也会启动一次构建。后续普通源码提交不会自动耗时编译；需要时手动触发。无需填写云服务密钥或模型配置。

构建复用 SDK 的入口：

```sh
./build.sh rk3308:glodon_xiaozhi_speaker_defconfig
./build.sh all
```

固定使用 GitHub 托管的 Ubuntu 22.04 x86_64，安装宿主依赖，清理预装开发工具，检查磁盘及 e2fsprogs 兼容性；缓存 Buildroot 下载包，不缓存编译结果。完整任务最多 6 小时，编译阶段最多 320 分钟，留出上传日志的时间。首次编译可能受上游源码下载、运行器资源和 SDK 自身兼容性影响。

下载缓存按 Buildroot 配置、包版本/校验文件和下载脚本建立分组，跨提交复用；只有下载内容变化才保存新快照，避免每个 commit 重复保存。同配置下失败构建已完成的下载也会保存，下次继续补齐；空目录和取消的任务不保存。旧依赖缓存可以作为补充下载的起点，包校验仍由 Buildroot 执行。缓存命中后仍会重新编译，不保存整个输出目录。

`Inspect restored downloads` 显示恢复后的磁盘占用；`Inspect updated downloads` 及运行摘要显示文件数和未压缩总大小。GitHub 的缓存不可覆盖，因此失败后补齐内容会生成新快照；旧快照由 GitHub 的仓库缓存淘汰策略清理，未自动增加付费容量。

完成后在该次运行页面的 **Artifacts** 下载：

- `xiaozhi-rk3308-*`：`update.img`、SPI NAND loader、各分区镜像、parameter、package-file、构建来源及 SHA-256。收集阶段检查镜像完整性、`package-file` 声明的文件及固定分区容量。关闭 `RK_MISC` 且打包清单未引用时允许省略 `misc.img`（该板关闭 recovery，默认属于此情况）；`build-info.json` 记录是否省略。RKDevTool 的升级固件入口使用 `update.img`；此工作流不连接设备、不执行刷机。
- `xiaozhi-build-logs-*`：完整入口日志和 SDK 的 `.log` 诊断文件，失败也上传。排除 `.env`、完整配置及中间产物；常见密码、令牌配置行会脱敏。固件保存 14 天，日志保存 7 天。

本阶段只验证**现有 SDK 小智配置能否构建**，尚未移植 xiaoai-device/audio，也不代表已经通过实机测试。这份配置为 AArch64、Linux 5.10、SquashFS、RTL8723DS、SPI NAND；与已备份的 ARMv7/Linux 4.4 原厂固件不同。其分区为 rootfs 40 MiB、oem 16 MiB、无 recovery。手动刷写前必须确认硬件和布局，并保留原始完整备份。

失败时先看失败步骤及日志末尾；依赖安装失败查 host 步骤，源码下载失败查 Buildroot 日志，分区超限查具体镜像大小。更改固件构建脚本（`host.sh`、`build.sh`、`collect.py`、`cache-state.py`）或固件工作流会自动重试构建；仅网络暂时故障可在 Actions 选择 **Re-run failed jobs**。

如在自己的 Linux x86_64 主机复现，从 SDK 根目录执行：

```sh
bash ci/host.sh
bash ci/build.sh
python3 ci/collect.py firmware
```

`host.sh` 需要 sudo 安装依赖；只有 GitHub 托管临时运行器才会清理预装工具。固件编译必须使用普通用户，不能使用 root。macOS 仅编辑代码，不运行 SDK 编译脚本。

## Mac 导入源码的注意事项

Git 的 `core.ignorecase=true` 会让 SDK 原有的 `*.s` 规则误排除大写 `.S` 汇编源码。首次云端构建因此在 U-Boot 报 `No rule to make target crt0_64.o`。仓库已补回 U-Boot/内核共 1602 个 `.S` 文件，添加保留规则，并在编译入口检查关键源文件已跟踪。`perf` 的忽略规则也改为仅忽略顶层程序，避免误排除 `Perf` 源码目录。

## Maskrom 下载 Boot 失败时的独立诊断包

Actions 中手动运行 **Package RK3308 diagnostic loaders**，或推送该工作流/打包脚本的修改，即可生成 `rk3308-diagnostic-loaders-*`。只检出必要目录、打包已有二进制，不编译内核和根文件系统，也不修改正常固件的 Loader 配置。

最初的 DDR V2.07 三频候选已在本机测试失败，不再重复生成；当前包使用下面的原厂匹配 DDR 路线。所有文件仅用于高级功能的“下载 Boot”，不执行 Flash 写入。

### 原厂匹配 DDR 的第二阶段诊断

三个 DDR V2.07 频率候选均失败后，诊断包改为两个候选：`01-original-ddr130-usb127.bin` 优先，失败后完全断电再试 `02-original-ddr130-usb139.bin`。二者均使用 DDR V1.30、589 MHz、UART2_M1，FlashBoot 保留 SDK SPI Flash V1.32，仅 USB 下载程序不同。DDR V1.30 官方二进制全部 10,210 字节与原厂备份偏移 34,816 字节处完全一致；USB V1.27 是同年代官方版本，不能声称它来自本机备份。来源提交及 SHA-256 固定在 `ci/loader-inputs/provenance.json`，打包前强制校验。

这两个文件只用在高级功能的“下载 Boot”，成功后先读 Flash 信息，不执行任何写操作。生成了文件和确认其格式不等于实机验证通过。原先失败的 DDR V2.07 三频候选不再重复测试。GitHub Action 继续提供此包，也支持以 `--merger` 指定本机可运行的 SDK 打包器，以便不等待云端直接打包。诊断阶段曾保持正常固件默认 Loader 不变；通过设备验证后，已按下节说明切换小智板专用配置。

本地打包方式：Linux 可直接运行打包脚本。Mac 如需复现，可在临时目录编译 SDK 的 `u-boot/tools/rockchip/boot_merger.c` 与同目录头文件（额外提供空的 `version.h`，编译参数 `-Dulong='unsigned long'`），再用 `python3 ci/package-diagnostic-loaders.py --merger /绝对路径/boot_merger --output /绝对路径/输出目录`。临时编译不修改上游 C 源码。交付前已独立解析 BOOT/RK3308 头、反解 471/472 的 RC4 载荷并逐字节比较输入，同时验证整包 CRC32；这些检查不等于硬件兼容性验证。

## 本机验证后的默认配置

小智板专用 `RK3308MINIALL_GLODON_DDR130.ini` 使用原厂逐字节匹配的 DDR V1.30（589 MHz UART2_M1）、USB V1.27 和 SDK SPI FlashBoot V1.32；通用 RK3308 INI 不修改。DDR V2.07 的三个频率候选均在本机下载 Boot 失败，V1.30 两个 USB 版本候选均成功，且已识别三星 Flash（0x35e00 个逻辑扇区）。本地 V1.30 整包已完成写入、Linux 5.10.198 aarch64 启动和 ADB 连接验证。

USB 统一由 SDK `usbdevice` 管理：profile 配置 `adb uac2`，移除启动后另行添加 UAC2/重新绑定 UDC 的 `S98uac2`。用户已通过 `/tmp/.usb_config` 配置和 SDK restart 验证 ADB 与 `UAC2Gadget` 同时枚举。该临时文件断电后消失，正式包通过 profile 保持双功能；修改后的正式包仍需验证冷启动。音频实际播放与麦克风采集尚待验证。

Windows 上，双功能设备父节点应使用 Microsoft USB Composite Device（usbccgp），音频子接口使用 usbaudio2，ADB 子接口再绑定 ADB 驱动；不要将整个复合设备绑定为 WinUSB。ADB 37 的新后端曾在 BOS 描述符读取失败，可在 PowerShell 用 `$env:ADB_USB_LEGACY="1"` 后重启 adb server。

连接后可运行 `cat /proc/asound/cards` 确认 `UAC2Gadget`，再执行 `aplay -D default /oem/prompt/system_poweron.wav` 验证机身扬声器。只读 SquashFS 根目录的 100% 使用率正常；未联网校时的日志可能显示 1970 年，不能当作真实事件日期。
