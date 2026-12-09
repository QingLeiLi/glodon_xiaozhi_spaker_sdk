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

失败时先看失败步骤及日志末尾；依赖安装失败查 host 步骤，源码下载失败查 Buildroot 日志，分区超限查具体镜像大小。更改 `ci/` 或工作流会自动重试构建；仅网络暂时故障可在 Actions 选择 **Re-run failed jobs**。

如在自己的 Linux x86_64 主机复现，从 SDK 根目录执行：

```sh
bash ci/host.sh
bash ci/build.sh
python3 ci/collect.py firmware
```

`host.sh` 需要 sudo 安装依赖；只有 GitHub 托管临时运行器才会清理预装工具。固件编译必须使用普通用户，不能使用 root。macOS 仅编辑代码，不运行 SDK 编译脚本。

## Mac 导入源码的注意事项

Git 的 `core.ignorecase=true` 会让 SDK 原有的 `*.s` 规则误排除大写 `.S` 汇编源码。首次云端构建因此在 U-Boot 报 `No rule to make target crt0_64.o`。仓库已补回 U-Boot/内核共 1602 个 `.S` 文件，添加保留规则，并在编译入口检查关键源文件已跟踪。`perf` 的忽略规则也改为仅忽略顶层程序，避免误排除 `Perf` 源码目录。
