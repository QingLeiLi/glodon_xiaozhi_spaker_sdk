# 小智蓝牙输出接入 Music Assistant

小智的 BlueZ 和 BlueALSA 发现已经配对且提供 A2DP 播放通道的设备。Device 通过 `audio_output.list` 提供在线输出，飞牛上的家庭 MCP 网关为每个输出建立独立的 Sendspin 播放器。每个播放器沿用自己的标识和状态目录，蓝牙断开后在 MA 中变为不可用，重新连接时恢复原有身份。配对操作在小智上完成。

启用蓝牙输出后，MA 将音频送到小智下挂的蓝牙设备。小智板载喇叭仍可用于本地提示和已配置的语音，但原来的“小智音响”板载 Sendspin 播放器会离线。每个下挂设备使用自己的 MA 软件音量。蓝牙输出当前复用单声道 PCM 流。

## 部署

1. 在 SDK 的 `master` 上运行 GitHub Actions 的 **Build RK3308 official BSP firmware**，使用成功构建的 RKDevTool 产物更新小智。沿用固件项目的部署流程，保留 `userdata` 里的 Device 和 Wi-Fi 配置。
2. 在 xiaoai 仓库根目录的 `settings.env` 中填好 `RK3308_DEVICE_HOST` 和 MA 配置，设置 `RK3308_BLUETOOTH_OUTPUTS=true`。运行 `sh build.sh gateway`。如果也启用了 `RK3308_AUDIO_ENABLED`，再运行 `sh build.sh agent`，同步更新 Agent 的设备配置。将产物中的配置及变更后的源码更新到飞牛，保留原有 `data`，重新构建网关并重启配置有变动的服务。现有小爱播放器继续使用原来的配置。
3. 将蓝牙音响切到配对模式。从 USB ADB 执行 `adb.exe shell`，进入小智后运行 `bluetoothctl`。执行以下命令，把地址换成扫描结果里的地址。

   ```text
   power on
   agent on
   default-agent
   scan on
   pair AA:BB:CC:DD:EE:FF
   trust AA:BB:CC:DD:EE:FF
   connect AA:BB:CC:DD:EE:FF
   scan off
   quit
   ```

4. 在 MA 的播放器列表启用新出现的蓝牙输出。若要和小爱、Web 共用进度，在 MA 创建或编辑「全屋播放」同步组，选择当前版本允许加入的在线播放器，再对这个组发起播放、暂停和跳转。队列归 MA 管理，新增蓝牙输出的入组由你在 MA 中选择。

## 验证

小智的 ADB shell 中运行：

```sh
bluetoothctl devices Paired
bluealsa-aplay -l
printf '%s\n' '{"capability":"audio_output","action":"list"}' |
  sh /etc/init.d/S80xiaoai-device call
```

已连接设备应出现在 `PLAYBACK` 的 A2DP 清单和 Device 输出中。配对记录在 `/userdata/xiaoai/lib/bluetooth`。如果音响上电后没有自动连上，在 `bluetoothctl` 中手动执行 `connect`。网关出现 `bridge.output_ready` 后，可逐个试播、检查断开和重连，再测同时连接两个端点及同步组播放。设备能否并发、Wi-Fi 与蓝牙共存时的稳定性及实际出声延迟需要实机确认。

要恢复板载 MA 输出，将 `RK3308_BLUETOOTH_OUTPUTS` 改回 `false`，按第 2 步重新生成和部署。小爱下挂蓝牙输出后续可以复用同一 Device 输出接口及网关发现机制。

## 网页管理

更新 Device 后，在同一个设备地址打开 `/bluetooth`，页面会直接读取蓝牙状态。让音响进入配对模式，点「扫描附近设备」，再选「配对并连接」。需要验证码时按页面提示操作。已配对设备可以单独连接、断开和忘记。忘记设备会删除这台小智保存的配对记录。页面显示的「可播放」来自 BlueALSA，播放器是否已注册请在 MA 中查看。ADB 配对命令也可继续使用。

网页通过同源的 `/bluetooth/control` 调用蓝牙操作。网关继续使用带 Bearer 鉴权的 `/v1/control`。蓝牙管理能力为 `bluetooth.list`、`scan`、`pair`、`confirm`、`connect`、`disconnect` 和 `forget`。耗时操作可用 `wait: "accepted"` 提交，并通过 `operation.get` 查询。配对时 `bluetooth.list` 可能返回当前确认项，`bluetooth.confirm` 使用对应的 `challenge_id`。管理模块通过 Rust 的 `Radio` 接口调用平台后端；小智使用 BlueZ，设备页面和控制协议可以复用到其他平台。已有 `audio_output.list` 继续为网关提供播放输出。
