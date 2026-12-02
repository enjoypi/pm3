# TODO

## 发布

- [ ] `install.ps1` 端到端验收：Windows 非管理员账户、`$env:HOME` 指向临时目录跑两遍（首装与升级）

## 覆盖率（按平台）

- [ ] Windows：推到 100%。缺口来自 `frameworks/tests/` 的 `cfg(unix)` e2e 未移植，按缺口大小依次移植：`logs_streams`→ `daemon_lifecycle`（`commands.rs`、`daemon/bootstrap.rs`、`daemon/socket.rs`、`cli.rs`）→ `install`（`install.rs`、`adapters/src/install/store.rs`）→ 其余。adapters 侧 `apps_file/env_file.rs`、`process/watcher.rs`、`unit/runner.rs` 的缺口来自单测里的 `cfg(unix)` 块

## 测试与 lint

- [ ] `daemon::actor` 的 `a_running_service_reports_its_resource_usage` 在 `just cov` 中偶发失败：Linux 上单测压测 300 次、`just cov` 连跑 3 次均未复现，待在 macOS 复现；疑点是 `ps` 超时或失败被静默吞成空采样（`adapters/src/process/ps_probe.rs`）
