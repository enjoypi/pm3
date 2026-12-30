# pm3 遥测约定

遵循 OpenTelemetry 规范 1.64.0，语义约定版本为 `https://opentelemetry.io/schemas/1.46.0`。本文只列 pm3 自有的名称，标准属性（`process.*`、`http.*`、`url.*`、`file.*`、`error.type`、`exception.*`）见官方语义约定。

名称须与代码一致，由 `arch_tests/tests/telemetry.rs` 检查：增删事件、span、指标或 `pm3.*` 属性时同步改本文。

## 去向

- `pm3.log`：daemon 的全部日志，每行一个 JSON
- OTLP Collector：`telemetry.otlp` 配置后，daemon 另外上传 logs、traces、metrics
- CLI 只把日志写到 stderr，不上传

```json
{"time_unix_nano":"1798593609123456000","timestamp":"2026-12-30T01:20:09.123456Z","severity_text":"WARN","severity_number":13,"event_name":"pm3.app.ready_timeout","body":"pm3 stops a service that never became ready","trace_id":"0af7651916cd43dd8448eb211c80319c","span_id":"b7ad6b7169203331","trace_flags":"01","scope":{"name":"usecases::supervisor_log"},"attributes":{"error.type":"timeout","pm3.app.name":"web"}}
```

- `trace_id`、`span_id`、`trace_flags` 仅在 traces 已上传且日志处于某个 span 内时出现
- 第三方库的日志没有 `event_name`

## 事件

| 事件 | 级别 | 含义 |
|---|---|---|
| `exception` | FATAL | daemon 内某个线程 panic |
| `pm3.api.request_accepted` | DEBUG | daemon 收到一个 API 请求 |
| `pm3.api.request_answered` | DEBUG | daemon 答复一个 API 请求，失败时带答复正文 |
| `pm3.app.batch_partially_started` | WARN | 批量启动只成功了一部分 |
| `pm3.app.dependency_failed` | WARN | 依赖未就绪，取消启动等待它的服务 |
| `pm3.app.exited` | INFO | 服务退出，pm3 不再重启它 |
| `pm3.app.exited_after_delete` | DEBUG | 已删除的服务退出 |
| `pm3.app.file_delete_failed` | WARN | 删不掉服务文件，下次启动会复活该服务 |
| `pm3.app.file_restore_failed` | WARN | 服务文件无法回滚，与正在运行的不一致 |
| `pm3.app.file_restored` | DEBUG | 启动被拒，服务文件已回滚 |
| `pm3.app.fingerprint_failed` | WARN | 算不出程序指纹，daemon 重启时会重启该服务 |
| `pm3.app.force_kill_failed` | WARN | 强杀失败，进程可能比服务活得久 |
| `pm3.app.force_kill_spared` | WARN | pid 已属于别的进程，放弃强杀 |
| `pm3.app.liveness_failed` | WARN | 存活探针连续失败，重启服务 |
| `pm3.app.memory_exceeded` | WARN | 内存超限，重启服务 |
| `pm3.app.operation_failed` | WARN | 一个监管步骤失败 |
| `pm3.app.operation_skipped` | WARN | 批量操作跳过一个服务 |
| `pm3.app.order_failed` | WARN | 排不出依赖顺序 |
| `pm3.app.probe_failed` | WARN | 就绪探针命令无法执行 |
| `pm3.app.probed` | DEBUG | 执行了一次就绪探测 |
| `pm3.app.ready` | INFO | 就绪探针通过，服务上线 |
| `pm3.app.ready_timeout` | WARN | 服务未在限期内就绪，停止它 |
| `pm3.app.reset` | INFO | 重启计数已清零 |
| `pm3.app.restart_dropped` | DEBUG | 排队中的重启已被取消 |
| `pm3.app.signalled` | INFO | 向服务发送了信号 |
| `pm3.app.stability_settled` | INFO | 服务已稳定运行，清零不稳定重启计数 |
| `pm3.app.start_failed` | WARN | 服务启动失败 |
| `pm3.app.started` | INFO | 服务已启动 |
| `pm3.app.stop_failed` | WARN | 服务停止失败 |
| `pm3.app.stopping` | INFO | 已要求服务停止 |
| `pm3.client.log_skipped` | DEBUG | `pm3 logs` 跳过没有可读日志的服务 |
| `pm3.client.request_answered` | DEBUG | CLI 得到 daemon 答复 |
| `pm3.client.request_failed` | DEBUG | CLI 未得到 daemon 答复 |
| `pm3.client.start_undecided` | WARN | CLI 无法确认服务是否已启动，保留服务文件 |
| `pm3.cron.armed` | DEBUG | 已排定下次定时触发 |
| `pm3.cron.unschedulable` | WARN | 算不出下次定时触发 |
| `pm3.daemon.directory_unrestricted` | WARN | 目录权限无法收紧到仅所有者 |
| `pm3.daemon.exception` | FATAL | daemon 因错误退出 |
| `pm3.daemon.handed_over` | DEBUG | 尚在停止的服务留给下一个 daemon 收尾 |
| `pm3.daemon.open_file_limit_requested` | INFO | 申请把打开文件数上限提到硬上限 |
| `pm3.daemon.runtime_file_stuck` | WARN | 运行时文件删不掉 |
| `pm3.daemon.runtime_files_foreign` | WARN | 运行时文件属于另一个 daemon，不动它 |
| `pm3.daemon.signal_received` | INFO | daemon 收到信号 |
| `pm3.daemon.start_lock_abandoned` | WARN | 清除过期的启动锁 |
| `pm3.daemon.started` | INFO | daemon 已启动 |
| `pm3.daemon.stopping` | INFO | daemon 退出，服务继续运行 |
| `pm3.env.app_loaded` | DEBUG | 已读取服务的环境变量 |
| `pm3.env.app_sealed` | WARN | 未配置解密身份，服务拿不到加密的环境变量 |
| `pm3.env.decrypt_failed` | WARN | 环境变量解密失败 |
| `pm3.env.decrypted` | DEBUG | 环境变量已解密 |
| `pm3.env.file_secured` | DEBUG | 环境变量文件已收紧到仅所有者 |
| `pm3.env.link_spared` | WARN | 环境变量文件是链接，不改其目标的权限 |
| `pm3.env.secure_failed` | WARN | 环境变量文件权限无法收紧 |
| `pm3.env.shared_loaded` | DEBUG | 已读取共享环境变量 |
| `pm3.env.shared_misplaced` | WARN | 共享环境变量文件放错目录，已忽略 |
| `pm3.env.shared_sealed` | WARN | 未配置解密身份，共享的加密环境变量不生效 |
| `pm3.install.step_finished` | DEBUG | `pm3 install` 完成一步 |
| `pm3.log.rotate_failed` | WARN | 某个日志轮转失败 |
| `pm3.log.rotated` | INFO | 日志已轮转 |
| `pm3.log.scan_failed` | WARN | 扫描不了日志目录 |
| `pm3.notification.failed` | WARN | 桌面通知发送失败 |
| `pm3.notification.sent` | INFO | 桌面通知已发送 |
| `pm3.process.adopted` | DEBUG | 接管了上一个 daemon 留下的进程 |
| `pm3.process.adopted_exited` | DEBUG | 接管的进程退出，读不到退出码 |
| `pm3.process.exited` | DEBUG | 子进程退出 |
| `pm3.process.pid_recycled` | WARN | pid 已属于别的进程，停止监视 |
| `pm3.process.probe_failed` | WARN | `ps` 无法执行 |
| `pm3.process.probe_refused` | WARN | `ps` 执行失败 |
| `pm3.process.probe_timeout` | WARN | `ps` 超时 |
| `pm3.process.probed` | DEBUG | 已查询进程是否存活 |
| `pm3.process.sampled` | DEBUG | 已采样进程的内存与 CPU |
| `pm3.process.signal_failed` | WARN | 信号未送达 |
| `pm3.process.signalled` | DEBUG | 信号已送达 |
| `pm3.process.spawn_failed` | WARN | 子进程创建失败 |
| `pm3.process.spawned` | DEBUG | 子进程已创建 |
| `pm3.resurrect.adopted` | DEBUG | 收回了上一个 daemon 留下的服务 |
| `pm3.resurrect.binary_unverified` | DEBUG | 读不了程序文件，无法比对指纹，保留幸存进程 |
| `pm3.resurrect.boot_unknown` | DEBUG | 无法判断主机是否重启过 |
| `pm3.resurrect.group_kill_failed` | WARN | 残留的进程组强杀失败 |
| `pm3.resurrect.group_killed` | WARN | 主进程已退出、子进程残留，强杀整个进程组 |
| `pm3.resurrect.reboot_detected` | WARN | 主机重启过，记录的 pid 全部作废 |
| `pm3.resurrect.rebooted_pid_spared` | DEBUG | 主机重启前的 pid，不发信号 |
| `pm3.resurrect.respawned` | DEBUG | 收不回服务，重新启动 |
| `pm3.resurrect.settled` | DEBUG | 完成了上一个 daemon 未做完的停止 |
| `pm3.resurrect.step_failed` | WARN | 一个恢复步骤失败 |
| `pm3.resurrect.stranded` | WARN | 读不到幸存服务的声明，停止它 |
| `pm3.resurrect.survivor_kill_failed` | WARN | 过期的幸存进程强杀失败 |
| `pm3.resurrect.survivor_killed` | DEBUG | 过期的幸存进程不响应停止信号，已强杀 |
| `pm3.resurrect.survivor_stop_failed` | WARN | 过期的幸存进程停不掉 |
| `pm3.resurrect.survivor_stopped` | DEBUG | 过期的幸存进程已停止 |
| `pm3.resurrect.unconfirmed_pid_spared` | WARN | 无法确认 pid 仍属于该服务，不发信号 |
| `pm3.sandbox.backends_listed` | DEBUG | 列出 Windows 沙箱后端 |
| `pm3.sandbox.directory_failed` | WARN | 创建不了沙箱要放行的目录 |
| `pm3.server.accept_failed` | WARN | 命名管道接受连接失败，将重试 |
| `pm3.server.drain_timeout` | WARN | 等待连接结束超时，强制退出 |
| `pm3.server.draining` | INFO | 正在等待连接结束 |
| `pm3.server.listening` | INFO | 开始监听 |
| `pm3.server.marker_failed` | WARN | socket 标记文件维护失败 |
| `pm3.server.owner_unknown` | WARN | 查不到 socket 的所有者，只靠文件权限把关 |
| `pm3.server.peer_refused` | WARN | 拒绝了其他用户的连接 |
| `pm3.state.app_unusable` | WARN | 已保存的服务无法从服务文件恢复 |
| `pm3.state.environment_unreadable` | WARN | 读不到服务的环境变量，停止读取状态文件 |
| `pm3.state.record_undecodable` | WARN | 状态文件中的一条记录无法解析 |
| `pm3.state.save_failed` | WARN | 状态文件保存失败 |
| `pm3.telemetry.export_failed` | WARN | Collector 未收下遥测 |
| `pm3.telemetry.export_recovered` | INFO | Collector 恢复接收遥测 |
| `pm3.telemetry.export_refused` | ERROR | 导出配置不可用，本次运行不导出 |
| `pm3.telemetry.flush_failed` | WARN | 退出前的最后一批遥测未送达 |
| `pm3.telemetry.install_skipped` | DEBUG | 日志输出已装过，忽略本次配置 |
| `pm3.telemetry.installed` | DEBUG | 日志输出已就绪 |
| `pm3.unit.command_failed` | DEBUG | 服务管理器命令没有退出码 |
| `pm3.unit.command_finished` | DEBUG | 服务管理器命令执行完 |
| `pm3.unit.command_skipped` | WARN | 跳过一条可选的服务管理器命令 |
| `pm3.unit.file_rolled_back` | WARN | 安装计划失败，已撤回写入的文件 |

## Span

| Span | 类型 | 含义 |
|---|---|---|
| `pm3.http.request` | SERVER | 一个 API 请求；上传名为 `{method} {http.route}`；`/health` 不建 |
| `pm3.command` | INTERNAL | 执行一个 API 请求，是上一项的子 span |
| `pm3.command_line` | CLIENT | 执行 `sops` 或 `kill`；上传名为程序名；只在已有父 span 时建 |
| `pm3.app.exit` | INTERNAL | 处理服务退出 |
| `pm3.app.restart` | INTERNAL | 执行到期的重启 |
| `pm3.app.fire` | INTERNAL | 执行到期的定时任务 |
| `pm3.app.force_kill` | INTERNAL | 强杀限期内未停止的服务 |
| `pm3.app.settle_ready` | INTERNAL | 处理就绪探针通过 |
| `pm3.app.settle_unready` | INTERNAL | 处理就绪超时 |
| `pm3.app.memory_restart` | INTERNAL | 内存超限而重启 |
| `pm3.app.liveness_restart` | INTERNAL | 存活探针失败而重启 |
| `pm3.daemon.resurrect` | INTERNAL | daemon 启动时恢复服务 |
| `pm3.daemon.shutdown` | INTERNAL | daemon 退出时收尾 |

daemon 自发的动作各自成为一条 trace，按 `pm3.app.name` 关联；周期轮询不建 span。

## 指标

| 指标 | 类型 | 单位 | 属性 | 含义 |
|---|---|---|---|---|
| `http.server.request.duration` | Histogram | `s` | 官方语义约定 | API 请求耗时 |
| `pm3.app.status` | UpDownCounter | `{app}` | `pm3.app.name`、`pm3.app.state` | 当前状态为 1，其余状态为 0 |
| `pm3.app.restart.count` | UpDownCounter | `{restart}` | `pm3.app.name` | 重启次数，`pm3 reset` 后归零 |
| `pm3.app.memory.usage` | UpDownCounter | `By` | `pm3.app.name` | 服务及其子进程的常驻内存 |
| `pm3.app.cpu.usage` | Gauge | `{cpu}` | `pm3.app.name` | 服务及其子进程占用的 CPU 核数 |
| `pm3.app.uptime` | Gauge | `s` | `pm3.app.name` | 本次启动至今的时长 |

每 `metric_interval_ms` 采样一次；未运行的服务不报内存、CPU 与时长。

## 属性

| 属性 | 含义 |
|---|---|
| `pm3.address` | 监听地址 |
| `pm3.alive` | 存活的进程数 |
| `pm3.app.count` | 服务数量 |
| `pm3.app.name` | 服务名 |
| `pm3.app.state` | 服务状态：`launching`、`online`、`stopping`、`stopped`、`errored` |
| `pm3.apps` | 服务名，逗号分隔 |
| `pm3.boot.current` | 当前的开机标识 |
| `pm3.boot.stored` | 状态文件里的开机标识 |
| `pm3.bytes` | 字节数 |
| `pm3.command.exit_code` | `ps`、`kill` 自身的退出码 |
| `pm3.config_root` | config 根目录 |
| `pm3.cron` | cron 表达式 |
| `pm3.drain_timeout_secs` | 等待连接结束的上限（秒） |
| `pm3.draining` | 尚在停止的服务数 |
| `pm3.duration_ms` | 耗时（毫秒） |
| `pm3.entries` | 环境变量个数 |
| `pm3.exit` | 退出方式：`code`、`signalled`、`unobserved` |
| `pm3.fire_at_ms` | 下次触发时刻（Unix 毫秒） |
| `pm3.from` | 安装步骤的来源 |
| `pm3.home` | pm3 根目录 |
| `pm3.identity.expected` | 预期的进程标识 |
| `pm3.identity.seen` | 实际的进程标识 |
| `pm3.limit_kib` | 内存上限（KiB） |
| `pm3.mode` | daemon 退出时如何对待服务 |
| `pm3.notification.body` | 通知正文 |
| `pm3.open_file_limit` | 打开文件数上限 |
| `pm3.operation.name` | 操作名 |
| `pm3.origin` | 环境变量来自明文还是加密文件 |
| `pm3.outcome` | `ok` 为处理，`ignored` 为忽略 |
| `pm3.owner.uid` | socket 所有者的 uid |
| `pm3.peer.uid` | 对端的 uid |
| `pm3.pids` | pid，逗号分隔 |
| `pm3.pipe` | 命名管道名 |
| `pm3.probe.kind` | 探针种类 |
| `pm3.reason` | pm3 自拟的原因 |
| `pm3.removed` | 文件是否已删除 |
| `pm3.request.id` | 请求 ID，CLI 与 daemon 一致 |
| `pm3.request.target` | 请求所指的服务 |
| `pm3.response.body` | 失败答复的正文 |
| `pm3.response.report_bytes` | 答复中报告的字节数 |
| `pm3.rss_kib` | 常驻内存（KiB） |
| `pm3.sampled` | 采到数据的进程组数 |
| `pm3.sandbox.backends` | 可用的沙箱后端 |
| `pm3.sandbox.mode` | 默认沙箱模式 |
| `pm3.sandbox.network` | 默认是否放行网络 |
| `pm3.signal` | 信号名 |
| `pm3.signal_target` | `kill` 的目标，负数为进程组 |
| `pm3.socket_path` | socket 路径 |
| `pm3.stale_after_ms` | 启动锁的有效期（毫秒） |
| `pm3.survivors` | 继续运行的服务数 |
| `pm3.telemetry.log_format` | 日志格式 |
| `pm3.telemetry.log_level` | 日志级别 |
| `pm3.telemetry.signal` | `logs`、`traces`、`metrics` |
| `pm3.threshold` | 探针连续失败的上限 |
| `pm3.timeout_ms` | 超时上限（毫秒） |
| `pm3.to` | 安装步骤的目标 |

## `error.type`

| 取值 | 含义 |
|---|---|
| `timeout` | 超过限期 |
| `signal` | 外部命令被信号终止 |
| 数字 | 外部命令的退出码，或 HTTP 状态码 |
| `response_too_large` | Collector 的答复超过 `max_response_bytes` |
| `signal_in_base_endpoint` | `telemetry.otlp.endpoint` 误带 `/v1/<signal>` |
| `crate::Type` 形式 | 出错的 Rust 类型 |
