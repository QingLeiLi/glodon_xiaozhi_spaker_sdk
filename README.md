# 广联达小智 RK3308 官方 BSP 系统

master 直接包含已下载的 Rockchip RKR8 SDK 完整源码（47 个组件），内核 5.10.209；legacy-sdk 保留旧系统。官方来源提交和 Git tree 记录在 projects/rk3308-firmware/baseline.lock.json，导入记录在 .xiaoai-baseline.json。板级适配与共用 Device 服务单独维护，完整固件由 GitHub Actions 构建。

```sh
# 克隆时获取 LFS 文件：
git lfs install
git clone --branch master https://github.com/QingLeiLi/glodon_xiaozhi_spaker_sdk.git
cd glodon_xiaozhi_spaker_sdk
sh projects/rk3308-firmware/build.sh --check
sh projects/rk3308-firmware/build.sh --provision --settings /path/to/xiaoai/settings.env
```

Actions 手动运行 firmware.yml，选择 master；直接 checkout（含 LFS）编译，无需额外 SDK 下载地址或原包 Release。根目录 build.sh 保留官方 SDK 入口，产品辅助命令统一使用上面的子项目脚本。详细流程见 [固件 README](projects/rk3308-firmware/README.md)，实测范围见 [STATUS](projects/rk3308-firmware/STATUS.md)。

完整 SDK 含大小写敏感的源码文件，Linux Actions 正常检出。本机 macOS 使用大小写敏感 APFS 磁盘映像 glodon_xiaozhi_spaker_sdk.sparseimage，挂载到 /Users/lql/Downloads/audio/glodon_xiaozhi_spaker_sdk；全部源码已完整检出，不再设置 skip-worktree，也没有第二个工作目录。

```sh
# 在 xiaoai 仓库中挂载（重启后进入 SDK 前执行）：
sh scripts/mount-sdk.sh
cd /Users/lql/Downloads/audio/glodon_xiaozhi_spaker_sdk
git switch master
# 查看旧系统时：
git switch legacy-sdk
git switch master
```

xiaoai 的 sh build.sh firmware 入口在需要时自动挂载。磁盘映像上限 48 GiB，按实际数据占用空间；Git 历史、所有分支、LFS 和本地私有部署配置均在其中，旧系统只保留为 legacy-sdk 分支。

Device 与小爱复用 Rust 源码，来源和文件校验值见 device-source.lock.json；在 xiaoai 提交修改后用 scripts/sync-sdk-device.py 更新快照。MCP 网关、MA Sendspin 和 Agent 继续在 xiaoai 项目维护。凭据仅在本地配置包和 userdata 中，不写入 Git 或公开固件。

保留官方各组件许可证，以及共用 Device 的 NOTICE.md、LICENSES/；产品层不将自己的许可证目录复制为运行时产物。
