# 共用 Device 控制器源码快照

源代码来自 xiaoai，校验和及来源提交见根目录 device-source.lock.json。仅 workspace 成员和 lockfile 做了构建范围适配，控制实现复用原源码。

固件的持久配置、服务管理和 MA/MCP 接入见 [RK3308 固件](../rk3308-firmware/README.md)，控制接口见 [API](../../docs/api.md)。修改控制器后由 xiaoai 的 scripts/sync-sdk-device.py 同步更新，不在两处手工维护。
