# dev_scripts：门禁与开发脚本

`just` 的复杂 recipe 都由这里的 Bun/TypeScript 驱动：

- `cargo_invocation.ts`：开发用 cargo 入口，`--cov` 时注入插桩 env；工具链由 `rust-toolchain.toml` 决定
- `cov.ts`：覆盖率门禁
- `reap.ts`：回收残留进程
- `monitor.ts`、`bench.ts`

`just typecheck` 报 `Cannot find type definition file for 'bun'` 是缺 `node_modules` ⇒ 先执行 `bun install --frozen-lockfile`

## 覆盖率门禁

- 门禁是 `just cov`：非测试代码先 line 与 branch MUST 100%，再 region MUST 100%；有 line/branch 缺口时只报它们
- `rust-toolchain.toml` 把仓内默认工具链定为 nightly（含 rust-analyzer 与裸 cargo）；`--release` 只用于 release CI 与 `just install`，二者 MUST 写 `cargo +stable`：toolchain 文件压过 rustup 默认与 `dtolnay/rust-toolchain@stable`
- 插桩靠 cargo-llvm-cov 的 `RUSTC_WRAPPER` 注入，参数不进 cargo 指纹 ⇒ `target/llvm-cov-target` MUST 只经 `cargo_invocation.ts --cov` 写入（`just build/test/cov`），裸 cargo 写入的未插桩产物会被当 Fresh 复用 ⇒ 文件从报告消失、门禁误判通过；`cov.ts` 以「4 个业务 crate 都在报告里且 branch 计数 > 0」兜底，已混入时用 `bun dev_scripts/cargo_invocation.ts --cov llvm-cov clean --workspace` 恢复
- `cov.ts` 只清 profraw、不清产物以复用增量编译；`report` 会扫进同名旧哈希二进制（nightly 升级、Cargo.lock 变化后残留）⇒ 跑完测试按 `--message-format=json` 的本次 executable 删除同名旧产物。nightly 的 build-dir 布局（`debug/build/<pkg>/<hash>/out/`）下旧产物可能不带哈希后缀（如 `out/pm3`），MUST 按去哈希后的文件名比对，否则旧源码的映射混入报告，lib 代码大面积显示未覆盖
- `just build` 产物带插桩，手动运行会在 cwd 写 `default.profraw`；要跑真机用 `just install`
- `target/llvm-cov-target` 出现 `os error 1392` 或 `ls` 报 `File exists` 时门禁数字不可信（子进程计数丢失）⇒ MUST 先 `mv` 走该目录重跑
- tracing 的 `log` 特性 MUST 保持关闭：开启后每个日志宏多展开一份「无订阅者时转发给 log crate」的分支，复用同一批字面量且永不执行 ⇒ 所有日志参数行恒为 0。axum 的默认特性会开启它 ⇒ axum MUST 关闭默认特性并显式列出其余特性
