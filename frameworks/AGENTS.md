# frameworks：入口与装配

`main.rs`、DI 装配、路由绑定、日志初始化、生命周期。无业务逻辑，无格式转换。内层类型只经 `adapters` 的具名重导出获得（见 `arch_tests/AGENTS.md`）。

## macOS `self_responsible` 与跳板

- 负责进程在进程诞生时定死，后代继承 ⇒ 跳板 `pm3 __disclaim` MUST 在 argv 最外层并用 `POSIX_SPAWN_SETEXEC`（pid、`ps lstart` 身份不变），故只许 `danger-full-access`（受限服务最外层是 `sandbox-exec`）
- exec 成功后跳板进程的 profraw 不落盘 ⇒ `disclaim::exec_disclaimed` MUST 保持无分支直线代码，由失败用例覆盖全部行
- 该字段不进启动指纹：改它不该让 daemon 重启时连带重启 sshd 断开会话。tmux server 归属取决于首个启动它的会话
- TCC 按 disclaim 时被启动的程序记账（同系统 sshd 要给 `sshd-keygen-wrapper` 授权）⇒ `script` 用 `sh -c 'exec …'` 包一层就得给 `/bin/sh` 授权，所有 sh 脚本跟着获权；面向用户的约束写在 `README.md`
- `responsibility_get_pid_responsible_for_pid` 在负责进程已退出的进程链里（如终端重启后仍存活的 tmux/herdr 会话）对每个进程都返回它自己 ⇒ 这种环境下观察不到「继承 daemon 的负责进程」，`self_responsible` e2e 以「测试进程与 daemon 都对自己负责」识别断链并改断言

## macOS `priority`

- apptype 与 QoS 夹紧在 spawn 时设定并遗传给全部后代 ⇒ 每个服务都经跳板 `pm3 __disclaim --disclaim <0|1> --process-type <N> --qos-clamp <N>` 启动，三个 setter 无条件调用，0 表示继承
- clap 默认 `--disclaim 1`、其余为 0，MUST 保持，使旧形态 `__disclaim -- prog` 语义不变：`just install` 换完二进制、交接之前，旧 daemon 会用新二进制拉起服务
- plist 的 `ProcessType` MUST 为 `Interactive`：`Standard` 会被 launchd 加 utility 夹紧，子进程无法解除，任何服务都到不了 interactive；`Background` 会让 daemon 整体落到 pri 4
- daemon 自降 MUST 只用线程 QoS（`runtime_for` 的 `on_thread_start`）：线程 QoS 不遗传，夹紧与 darwinbg 会遗传给服务
- 跳板让 spawn 本身恒成功 ⇒ `disclaim::wrap` 先同步拒绝不可执行的 `program`，保住「批量启动半成功即回滚」；ENOEXEC 仍只能由跳板写入服务的错误日志
- lib 单测里 `current_exe` 是测试二进制，跳板由 `platform::trampoline_program` 的 sh 替身顶替
- 观测读 `proc_pidinfo` 的 `pti_priority`/`pth_priority`（`getpriority` 恒为 0）。刚 fork 的子进程 `pti_priority` 先读到 31，约百毫秒内才落到夹紧后的档位 ⇒ 断言 MUST 轮询到稳定值（`tests/priority.rs` 的 `settled_priority`）
- e2e MUST NOT 用 `taskpolicy` 模拟后台父进程：它设的 ext darwinbg 无法解除

## Windows 沙箱跳板

- 每个受限服务由常驻的 `pm3 __sandbox` 看护（原因见 `adapters/AGENTS.md` 的「沙箱」），pm3 记录、停止、采样的都是跳板的 pid
- 退出码 MUST 用 `std::process::exit` 透传：`ExitCode` 只有 8 位，Windows 退出码是 32 位
- 启动失败由跳板写进服务的错误日志并以非零码退出，走既有退避与熔断；`program` 不可执行则在 `SandboxCommandWrapper::wrap` 同步拒绝，保住「批量启动半成功即回滚」

## 遥测（`telemetry/`）

### 导出

- 用官方 `opentelemetry-otlp` 编码，但 MUST 关闭其重试（`RetryPolicy::disabled()`）并注入自有 `Courier`：自带的重试每次重新计时、截断 `Retry-After`、丢失连接失败原因，不满足规范
- 它会读进程环境的 `OTEL_EXPORTER_OTLP_HEADERS` ⇒ `Transport` 只放行 `Content-*` 与 User-Agent，防止 token 发错地址
- SDK 的 logs、traces 关闭时吞掉导出失败，只有 metrics 返回错误 ⇒ `pm3.telemetry.flush_failed` 通常只见 metrics，其余看 `pm3.telemetry.export_failed`
- 全局 subscriber 与全局 meter 持有 provider 的克隆 ⇒ MUST 由 `TelemetryExport` 析构时显式关闭；它 MUST 在 `serve_instance` 返回后才析构，使实例锁先释放、再等待发送
- 导出线程由 SDK 创建，`runtime_for` 的 `on_thread_start` 管不到 ⇒ 在 `Courier::send_bytes` 里自降 QoS，首次发送前仍是标准档
- TLS：unix 用 rustls + ring，Windows 用 native-tls（ring 的 C 代码在 macOS 上交叉编译不过，`just check-windows` 会失败）。rustls 弃用 ring 只因缺后量子密钥交换；换 aws-lc-rs 会显著增加编译时间与体积
- 证书与私钥不匹配时 ureq 会 panic ⇒ MUST 先经 `platform::check_identity` 校验
- 全局 subscriber MUST 用 `set_global_default` 安装，不用 `try_init`：后者会装 `log` 桥，debug 级时 ureq、rustls 的日志灌进 `pm3.log`
- SDK 的诊断经 tracing 进 `pm3.log`，但 bridge MUST 排除 `opentelemetry*` target，否则回灌

### 日志、span、指标

- 点分字段 MUST 包在 `{ }` 内，`name:` MUST 写在 `target:` 之前，否则宏编译不过
- span 的整数字段 MUST 先转 `i64`，u128 一律先转 u64，否则变成字符串；`otel.name` 只在创建 span 时有效
- 稍后才 `record` 的字段 MUST 在创建时声明为 `Empty`，否则静默丢弃
- `FilterFn::with_max_level_hint` 不过滤，闭包内 MUST 自行比较级别
- SERVER span 不声明 `error.type`，因此下层的 `fail_span` 不会误标它；5xx 由中间件经 OTel API 写入
- actor 与 HTTP 处理不在同一任务 ⇒ span 随 `DaemonCommand` 传递；`TaskBoard` 的长任务 MUST NOT 持有 span，否则 span 数天不结束
- 指标采样（`daemon/survey.rs`）MUST 在 actor 之外跑 `ps`：`ps` 卡住不得阻塞服务管理
- `cargo test` 的全局 subscriber 是 `TraceAll`，`Span::current()` 恒为空 ⇒ 断言 span 用 `test_trace::SpanLog`，断言上传内容用 `telemetry::test_helpers::Recording`
- SDK 在导出线程内抑制遥测，`with_default` 也只对当前线程生效 ⇒ 断言导出告警 MUST 在测试线程直接调 `Courier`

## 测试替身脚本

- macOS 首次执行新建的 shebang 脚本会被内核挂在 `_dyld_start`，等 `syspolicyd` 做 Gatekeeper 扫描（日志 `GK performScan`）：单次约 0.5–0.8 秒，并发 8 个时排队到约 3 秒 ⇒ 5 秒预算的用例成片超时
- 终端的「开发者工具」豁免要求负责进程仍在运行：图形终端里直接执行约 5ms；复用器（如 `herdr server`）若由已退出的终端实例启动，其下的进程各自对自己负责，TCC 仍显示已授予，扫描却照做，症状是「单跑全过、整包必挂」
- 同一文件再次执行走缓存（约 7ms），经符号链接执行同样命中 ⇒ 测试替身 MUST NOT 每个用例新写可执行脚本：用仓内固定脚本（`test_support/pm3-trampoline`），行为各异的替身用 `adapters/test_support/stand_in_fixture_tests.rs` 的 `stand_in`（符号链接指向 `sourcing-launcher`，脚本体写在旁边的 `<名字>.body` 里由它 source），内容固定的坏可执行文件用 `link_fixture`；MUST NOT 直接写替身路径，会顺着符号链接改掉仓内文件
- 例外，仍写真实文件：会被 pm3 覆盖的路径（install 的 destination，写入会顺着链接改掉仓内文件）、断言程序指纹变化的用例（链接目标不变 ⇒ 指纹不变）

## Windows 覆盖率

- `std::process::exit`（含 clap 的 `--version`/`--help`/解析失败）直接 `ExitProcess`，不跑 CRT atexit ⇒ 子进程 profraw 不落盘，这些路径在 Windows 门禁里恒为 0 命中；只有 `main` 返回 `ExitCode` 的路径计入
- `tests/` 的 e2e 多数为 `cfg(unix)` ⇒ Windows 的 frameworks 覆盖率只能靠逐个移植 e2e 补

## daemon actor

- spec 解析（可能等 sops 数十秒）MUST NOT 在 actor 里串行 await：`admission.rs` 在后台按 `pm3.spec_resolve_concurrency` 并发解析，结果以 `DaemonEvent::Resolved` 回投；liveness 探测同理以 `ProbeLiveness` effect 外包、`LivenessChecked` 回投（带 generation，过期丢弃）
- 解析期间涉及同名服务的后续命令 MUST 排队（`parked`），且排在已排队的同名命令之后，否则 `start web` 未解析完时 `stop web` 先执行，顺序颠倒

## daemon 实例锁与定时器

- **单实例靠 `instance_lock` 的 flock，MUST 先拿锁再删旧 socket**：只看 socket 能否连上会让并发启动的两个 daemon 都判定「无人在跑」并互删 socket；锁随进程退出自动释放，不留陈旧状态。退出时只删 pid 文件仍指向自己的运行时文件，CLI 侧拿到锁才清理
- cron 定时器 MUST 按墙钟分段睡眠（每段至多 `pm3.timer_recheck_ms`）：tokio 的单调时钟在 macOS 睡眠期间不走，一次睡到底会让唤醒后的触发推迟整段睡眠时长
