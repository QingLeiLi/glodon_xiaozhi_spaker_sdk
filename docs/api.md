# 控制协议 v1

主音量设置仍走原厂 mphelper；当前 native 后端会在设置后读回逻辑值，不匹配报错且不重试。成功返回中的 logical_volume_verified=true 仅说明逻辑读回一致，不能把它解释为音响已测量或两路 mixer 已同步；state_verified/mixer_state_verified 仍为 false。通道区别和对话降音见 [能力表](capabilities.md) 与 [混音说明](music-ducking.md)。

## 入口

- `GET /`、`/test`、`/device.html`：内置浏览器验收页面，无令牌也可读取静态界面；不包含凭据，控制与事件仍使用 Bearer，同源访问，无 CORS 例外。

- `POST /v1/control`：单条、批量、查询、异步操作查询。
- `GET /v1/events`：SSE 实时事件。
- `GET /health`：存活检查，不要求 HTTP 令牌，不执行硬件命令。

TCP 和 Unix Socket 使用同一 HTTP 协议。CLI 将请求发往 Unix Socket；Rust 调用可直接使用库的 `transport::local_call`。Unix Socket 由 0700 目录与 0600 socket 保护，不要求令牌。配置的 HTTP 令牌对 loopback 请求也生效。

## 单条请求

```json
{"id":"req-1","capability":"volume","action":"set","params":{"value":35},"wait":"completed","timeout_ms":30000}
```

`id` 可省略并自动生成；它用于关联请求，不提供去重或幂等保障。`params` 默认为 `{}`。未知字段、非法枚举、能力参数错误均拒绝，HTTP 不提供任意 Shell 执行入口。

`wait` 默认 `completed`，等待命令/进程退出；`accepted` 则立即返回操作 ID：

```json
{"id":"req-1","status":"accepted","data":{"operation_id":"..."}}
```

查询异步结果：

```json
{"capability":"operation","action":"get","params":{"operation_id":"..."}}
```

查询响应的 `data` 为原请求的完整响应，运行中 `status:running`，结束后为最终状态。操作记录只存内存，重启丢失；终态记录最多保留约 10 分钟，容量满时可提前淘汰最早的终态记录。最多保存 128 项；全为运行中任务时拒绝新异步任务。

每条命令 `timeout_ms` 默认 30000，包含排队时间；普通操作上限 120000。`speech.speak` 与 `playback.play` 可明确指定最多 86400000（24 小时），例如长音乐播放使用 `wait:accepted, timeout_ms:3600000`。超时会取消当前等待并清理受管理的子进程组。首版不实现无限期音乐队列。

## 批量请求

```json
{
  "id":"batch-1",
  "execution":"sequential",
  "on_error":"stop",
  "wait":"accepted",
  "commands":[
    {"id":"a","capability":"volume","action":"set","params":{"value":35}},
    {"id":"b","capability":"speech","action":"speak","params":{"text":"你好"}}
  ]
}
```

批次包含 1..32 条命令，命令 ID 在批次内必须唯一，不支持嵌套批次。所有参数及当前能力可用性在执行前完成校验，任一无效则整批拒绝。运行时失败可能发生在执行开始后，不承诺事务或回滚。

| 参数 | 值 | 语义 |
|---|---|---|
| execution | sequential（默认） | 按请求顺序派发 |
| execution | parallel | 最多 4 条同时执行，响应仍按请求顺序排列 |
| on_error | stop（默认） | 观察到失败后停止派发后续命令 |
| on_error | continue | 继续派发剩余命令 |
| 批次 wait | accepted | 异步执行整个批次，通过 operation.get 查询 |
| 命令 wait | accepted | 只等待该命令进入异步执行，不等待其最终结果 |

顺序批次若需要“播报结束再关灯”，让播报保留 `wait:completed`；整个批次可使用 `wait:accepted`。单条命令使用 `accepted` 后，其后续失败不反向中止已经继续的批次。并发停止不会撤销已经在执行的命令。

整个批次执行上限 120 秒。超时取消批次中正在等待的命令；已明确接受为独立异步操作的子命令继续其自身生命周期。不同请求之间没有事务隔离，另一请求可在批次两条命令之间改变音量或灯效。

## 响应与错误

单条响应包含 `id/status/data` 或 `id/status/error`。批次另含 `results`，逐条给出结果；停止后未执行项为 `skipped`，其 `data.reason` 为 `STOPPED_ON_ERROR`。

批次顶层状态可能为 `completed`、`accepted`、`failed`、`partial_failed`。批次内部分失败以 HTTP 200 和逐条结果表达；整批预校验失败使用对应 HTTP 错误码。

| 错误码 | HTTP |
|---|---:|
| INVALID_REQUEST / INVALID_PARAMS / UNSUPPORTED_WAIT | 400 |
| UNAUTHORIZED | 401 |
| NOT_FOUND / UNKNOWN_OPERATION | 404 |
| RESOURCE_BUSY | 409 |
| CAPACITY_EXCEEDED | 429 |
| DEVICE_COMMAND_FAILED | 502 |
| CAPABILITY_UNAVAILABLE | 503 |
| TIMEOUT | 504 |

限制：请求体 256 KiB、最多 64 个连接、最多 16 个普通同步请求/异步批次、最多 4 条普通命令同时执行。异步命令另由操作表和命令槽限制。单条停止操作与操作查询绕过普通执行槽，避免满载时无法停止和查询。

## 事件

事件包括 `command.finished`、`operation.finished`，以及有 `mphelper` 时的 `playback.changed`。原生播放状态仅覆盖其报告的通道。

SSE 只提供订阅后的实时事件，不保存历史，也不支持 `Last-Event-ID` 重放。慢消费者超过 128 项缓冲时收到 `event:gap`；客户端应重新查询状态。心跳每 15 秒发送。

## PCM

`pcm.start` 的参数包含 `stream:"main"`（默认）、`pcm:"default"`、`channels`、`bits_per_sample`、`sample_rate`、`period_size`、`buffer_size`。`pcm.write` 使用 `data_base64`，每块解码后 1..32768 字节并按帧对齐；其完成仅表示入队，不代表已播放。`pcm.stop` 丢弃剩余缓冲并停止播放器。

新增 `music`、`voice` 独立通道，允许两者并行；所有 start/write/stop 请求携带相同 `stream`。`voice` 必须指定 `pcm:"notify"`，`music`/`main` 必须指定 `pcm:"default"`。main 与具名通道互斥。省略 stream 的 stop 只停止 main；playback.stop 停止全部输出。`device.info` 的 `pcm_streams` 列出协议支持的通道。参见 [混音与升级](music-ducking.md)。

## 相对主音量与 RK3308 按键事件

```json
{"capability":"volume","action":"adjust","params":{"delta":5}}
```

adjust 在同一个主音量锁内读取实时值、调整并读回，避免查询和设置之间被物理键或 MA 滑块插入。delta 支持 -10..-1、1..10，结果限制为 0..100。小爱使用现有主音量模板；ALSA profile 使用自己的 master 控制器。

RK3308 profile 的 device.info 声明 button_events、event_epoch 与 event_clock_ms。button.pressed 是实时按键事件，不是普通工具返回；网关订阅现有 /v1/events 并按进程及单调时钟验证新鲜度，再使用 Sendspin 控制当前播放组。MCP 的事件缓存用于观察，不用于补发物理控制。详见 [RK3308 固件按键说明](../projects/rk3308-firmware/README.md#物理按键)。
