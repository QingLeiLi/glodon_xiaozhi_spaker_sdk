# 广联达小智 RK3308 官方 BSP 系统

`official-bsp` 分支独立维护系统配方；原 master 保留恢复参考。官方 RKR8 组件固定提交，内核 5.10.209，DDR1.30/USBplug1.27 采用已验证兼容输入。固件交给 GitHub Actions 构建。

```sh
sh build.sh firmware --check
# 使用已有 xiaoai 的私有配置，不把配置写入 Git：
sh build.sh firmware --provision --settings /Users/lql/Downloads/xiaoai/settings.env
```

详细构建、来源校验、SDK 下载、刷机和部署见 [固件 README](projects/rk3308-firmware/README.md)，验收范围见 [STATUS](projects/rk3308-firmware/STATUS.md)。

GitHub Actions 使用已有 `.github/workflows/firmware.yml` 入口，运行时选择 **official-bsp** 分支。SDK 原包分卷可从现有 `xiaoai/target/rk3308-sdk-parts/` 上传到本 SDK 仓库的 `sdk-rk3308-rkr8` Release；也可使用 RK3308_SDK_URLS secret。

Device 与小爱共用同一套 Rust 控制代码，来源和每个文件校验值在 [device-source.lock.json](device-source.lock.json)。后续在 xiaoai 仓库提交 Device 修改后，运行 `python3 scripts/sync-sdk-device.py /path/to/this/worktree` 更新快照，再审查并提交。本分支只携带 Device 源码和构建依赖；MCP 网关、MA Sendspin、Agent 继续由 xiaoai 项目维护。

源码许可证见 NOTICE.md、LICENSES/ 及各上游许可证；这些资料不被复制进刷机产物。
