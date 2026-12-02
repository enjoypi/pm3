# arch_tests：依赖方向守卫

`src/lib.rs` 为空壳；全部断言在 `tests/architecture.rs`，直接解析各 crate 的 `Cargo.toml` 与 `lib.rs`。

## 依赖方向（读 `Cargo.toml` 的 `[dependencies]`；`usecases` 只在运行时依赖表禁 tokio，dev 表允许）

- `frameworks` ✗ `usecases` / `entities`
- `usecases` ✗ `adapters` / `frameworks` / `axum` / `serde` / `serde_json` / 运行时 `tokio`
- `entities` ✗ `usecases` / `adapters` / `frameworks` / `serde` / `serde_json` / `tokio`
- `adapters` ✗ `frameworks`

## 重导出必须具名（读 `lib.rs`，禁 `pub use inner::*;`）

- `usecases` 具名重导出 `entities`；`adapters` 具名重导出 `usecases`
- `frameworks` 只能经 `adapters` 的具名重导出拿到内层类型：新增类型时在 `adapters/src/lib.rs` 加一行，MUST NOT 图省事写 glob

## 不得逃避覆盖率（扫除 `arch_tests` 外每个成员的全部 `.rs` 及其 `Cargo.toml`）

- 源码 ✗ `#![feature(`、`coverage(off)`、`coverage_nightly`（去掉空白后匹配）
- 成员 `Cargo.toml` ✗ `[features]`
- 理由：覆盖不到的代码要补测试或删掉；发布用 stable，nightly 特性不可用；`[features]` 让一份代码分叉成多条编译路径，门禁只看得到其中一条
