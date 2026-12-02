# usecases：应用业务规则

Interactor 与 Output Port（trait）。与外层交互只经 `ports/` 下的 trait；实现在 `adapters`，注入在 `frameworks`。

- 全局环境值（`EnvScope::Global`）不进启动指纹（`sorted_env`），`Injected`（HOME）与 `App` 保留：改共享 `pm3.env` 不能让所有服务被驱逐重启。可预期的副作用：全局与服务声明**同名键**时服务那条被丢弃，指纹少一行，服务重启一次。这是对的（生效值换了来源），但出人意料
- `unstable_restarts`（熔断依据）只在进程退出时重算 ⇒ 健康运行数小时的服务仍带着陈旧计数。liveness 周期任务在记录运行超过 `min_uptime_ms` 后经 `query::settle_stability` 清零。该函数 MUST 保持为 `query.rs` 里的**非泛型**函数：写进 `Supervisor::on_*` 后其 region 按 `impl Ports` 的各实例拆分，补多少测试都填不满
- `pm_id` 从 **1** 开始，复用已删服务留下的空号（`ProcessTable::lowest_free_pm_id`）。记录是唯一事实来源，稀疏的 `dump.yaml` 不会把新 id 推到末尾
- liveness 检查 MUST 跳过 `autorestart: false` 的服务：失败路径是 stop → 熔断 → `GiveUp` → `Errored`，监视一个操作者要求不自愈的服务只会杀掉它
