# TODO

## 发布

- [ ] `install.ps1` 端到端验收：Windows 非管理员账户、`$env:HOME` 指向临时目录跑两遍（首装与升级）
- [ ] 打标签 `v2.0.0` 发布：须先通过下面的 MXC 沙箱真机验收

## Windows

- [ ] MXC 沙箱真机验收（Windows 11 26100.9550 / 26200.9550 或更高、非管理员账户）：
  - `cargo nextest run --workspace --run-ignored all` 全过
  - `denied` 含不存在的路径时服务仍能启动
  - 程序启动失败在 1 秒内退出，否则超过 `min_uptime_ms` 而永不熔断
  - `pm3 stop` 受限服务不报错；若 `taskkill` 与 job 终止竞争而返回非零，改 `adapters/src/process/kill_signaler.rs`：非零时复查进程，已消失即算成功
  - 连续升级两次均成功，在跑的受限服务 pid 不变
  - 注销后重新登录，受限服务由计划任务拉起
  - release 构建输出的遥测 provider 定义无路由组
- [ ] 真机验证遥测经 https 与双向 TLS 导出（Windows 用 native-tls，CI 与 macOS 都测不到）
- [ ] 实测 mxc-sdk 给 Windows release 构建增加的编译时间与体积
- [ ] 确认 CI 的 `windows-latest`（Windows Server）能否用 ProcessContainer；能则去掉 `frameworks/tests/sandbox_windows.rs` 的 `#[ignore]`，并同步根 `AGENTS.md`
- [ ] `pm3.search_path` 的默认值用 `:` 分隔，查找时又不补 `.exe` ⇒ 裸程序名找不到，`script` 只能写绝对路径

## 覆盖率（按平台）

- [ ] Windows：推到 100%。缺口来自 `frameworks/tests/` 的 `cfg(unix)` e2e 未移植，按缺口大小依次移植：`logs_streams`→ `daemon_lifecycle`（`commands.rs`、`daemon/bootstrap.rs`、`daemon/socket.rs`、`cli.rs`）→ `install`（`install.rs`、`adapters/src/install/store.rs`）→ 其余。adapters 侧 `apps_file/env_file.rs`、`process/watcher.rs`、`unit/runner.rs` 的缺口来自单测里的 `cfg(unix)` 块

## 测试与 lint

- [ ] `daemon::actor` 的 `a_running_service_reports_its_resource_usage` 在 `just cov` 中偶发失败：Linux 上单测压测 300 次、`just cov` 连跑 3 次均未复现，待在 macOS 复现；疑点是 `ps` 超时或失败被静默吞成空采样（`adapters/src/process/ps_probe.rs`）
