# usecases：应用业务规则

Interactor 与 Output Port（trait）。与外层交互只经 `ports/` 下的 trait；实现在 `adapters`，注入在 `frameworks`。

- 全局环境值（`EnvScope::Global`）不进启动指纹（`sorted_env`），`Injected`（HOME）与 `App` 保留：改共享 `pm3.env` 不能让所有服务被驱逐重启。可预期的副作用：全局与服务声明**同名键**时服务那条被丢弃，指纹少一行，服务重启一次。这是对的（生效值换了来源），但出人意料
- `unstable_restarts`（熔断依据）只在进程退出时重算 ⇒ 健康运行数小时的服务仍带着陈旧计数。liveness 周期任务在记录运行超过 `min_uptime_ms` 后经 `query::settle_stability` 清零。该函数 MUST 留在 `query.rs` 且非泛型，不能写进 `Supervisor::on_*`（理由见根 `AGENTS.md` 的泛型 region 条）
- `pm_id` 从 **1** 开始，复用已删服务留下的空号（`ProcessTable::lowest_free_pm_id`）。记录是唯一事实来源，稀疏的 `dump.yaml` 不会把新 id 推到末尾
- liveness 检查 MUST 跳过 `autorestart: false` 的服务：失败路径是 stop → 熔断 → `GiveUp` → `Errored`，监视一个操作者要求不自愈的服务只会杀掉它
- 被 defer 的服务按 `DeferredStart.mode` 拉起：`start` 批次用 `Register`（定时任务只上弦），resurrect 用 `Fire`（交接前在跑的任务要重跑）⇒ MUST NOT 在 `launch_waiter` 写死 `Register`
- 启动失败（`restart_now`、`launch_waiter`、resurrect respawn）统一走 `launch_failed`，按 0 秒崩溃计入退避与熔断；只对已落定（settled）的记录生效，信号失败等「未开始启动」的错误不能把在跑的服务记成 Stopped
- 退避重启的到期时刻存进 `restart_due_at_ms` 并随 dump 持久化；shutdown MUST NOT 清它，否则 daemon 交接时退避中的服务永久停在 Stopped
- **未确认身份的 pid MUST NOT 发信号**：pid 会被内核复用，只有 `fingerprint::identity_confirmed`（存活且 `lstart` 令牌与记录一致）成立才 terminate/kill；令牌缺失、读不出（`Unreadable`）一律按「不是我们的进程」放弃，宁可留下孤儿也不误杀邻居
- cron 重新上弦的起点取 `max(now, 上次触发时刻)`（`TimerState::arm_floor`）：时钟回拨后从 `now` 起算会再次排到刚跑过的周期
