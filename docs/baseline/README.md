# RK3308 SDK 基准决定

截至 2026-12-12，选择 **RK3308 Linux 5.10 RKR8 参考 SDK** 作为下一阶段导入对象。依据是 [Radxa 官方构建文档](https://docs.radxa.com/en/rockpi/rockpis0/other-os/buildroot) 中明确列出的 `rk3308_linux5.10_rkr8_sdk.repo.tar.gz`；页面将“下载 Rockchip Reference SDK”和“添加 Radxa 板级支持”分开。这里只取前者，不能执行后续切换 Radxa kernel/device/rkbin 分支的步骤作为原始基线。

**这是基准版本选择，尚不是原包验证完成，也不宣称它是瑞芯微当前最新发布版。** 当前仅确认发布说明和公开链接；MEGA 下载元数据在本机连接超时。原包 SHA-256、准确 kernel 补丁号和所有组件提交，必须读取下载包及 manifest 后填写，不能由 RKR8 名称推断，也不能直接沿用现有快照的 5.10.198。机器可读状态见 [selection.json](selection.json)。

## 下载

- [百度网盘](https://pan.baidu.com/s/1RWrkBVUtrAAEEu1dn_G0ww?pwd=e9nj)，提取码 `e9nj`。
- [MEGA](https://mega.nz/file/Jr4iVQrZ#YJl0XwnueoDA2uwXSc3y0H_FfSr3Dn2NMa-F_anCfyg)。

取得原包后先保留原文件，不覆盖 `glodon_xiaozhi_spaker_sdk`。新源码应放入单独的 `rk3308-official-sdk` 目录。先核对归档内容确有 `.repo/manifests` 和离线对象库，再在 Linux 构建环境按原包说明执行 `.repo/repo/repo sync -l`。记录压缩包 SHA-256、原始 manifest、`repo manifest -r` 导出的固定提交清单及其 SHA-256。只有每个关键组件都能检出，才能将 `pristineTreeVerified` 改为 true。

## 为什么本轮不选 6.1 或主线

瑞芯微公开仓库中的 `develop-6.1` 内核可获取，但本轮未取得 RK3308 6.1 完整 SDK 发布包、配套 manifest 和组件版本。不能将几个仓库的最新分支拼成“官方最新 SDK”。如后续拿到官方授权的完整 6.1 发布包，可重新比较，不将公开搜索不到等同于官方未发布。

主线 6.18 支持 SoC 的主要外设，但 RK3308 Codec 驱动明确拒绝 B 修订版；BSP 的硬件 VAD 和 `rkflash` NAND FTL 路径不能直接沿用。它作为独立迁移方向，当前不混入 BSP 基线。

## 分层与参考内容

原包作为只读上游基准，使用原包配套的 kernel、U-Boot、rkbin、Buildroot 和工具链，不分别追最新。

本机适配另行维护：DDR V1.30（589 MHz UART2_M1，10,210 字节与原厂备份匹配）、USB V1.27/SPI FlashBoot V1.32、机身设备树/引脚/电源域、分区与 NAND 支持、ALSA 路由、按键，以及 SDK 统一创建 ADB/UAC2。每项记录来源、改动和验证结果。已有用户实测：新版 Loader 下载、Flash 识别、整包写入、Linux 5.10 启动、ADB，以及临时配置下 ADB/UAC2 同时枚举；不能把这些结果直接算作新基线通过。

当前仓库和 `audio/xiaozhi-rk3308` 固件保留作恢复与参考。个人 `speaker_app`、WebUI、模型、登录 banner、云接口配置及其自启动逻辑，不迁入新产品。这里的“剥离”针对产品依赖和自定义内容；原始版权、合法署名和许可证仍保留在参考源码及相应许可证记录中。

## 当前完成范围

已确定下一阶段要导入的基准版本、来源和验收门槛；本次没有替换内核、修改构建默认目标、移除可启动固件或生成新的刷写包。下一步的必要输入是原始完整 SDK 包。未取得原包前不通过清理个人快照冒充官方基线。
