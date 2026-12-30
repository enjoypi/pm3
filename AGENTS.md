pm3：带严格沙箱隔离的极简 pm2。同一个二进制既是 CLI 又是常驻 daemon，经 unix socket（Windows 为命名管道）通信。AGENTS.md 只记坑：跨层的放这里，单层的下沉到各 crate 的 AGENTS.md。

## 项目差异（其余见 `~/.agents/AGENTS.md`）

1. 存储与日志时间用 UTC；面向人展示时标注时区（如 2026-07-17 09:20:09 UTC+8）并支持 TZ 环境变量
2. 遥测严格遵循 OTel 规范：每条日志 MUST 有事件名 `pm3.<域>.<事件>`，字段用语义约定或 `pm3.*` 属性，MUST NOT 用 `feature`/`action`/`result`；清单见 `docs/telemetry.md`，增删时同步，由 `arch_tests` 检查
3. 多轮改动合并为一个 git commit；commit message 少于 64 个 UTF-8 字符；TASK-ID 由用户提供或取自最近 git log，没有则留空

## 目录布局

- **macOS 与 Linux 刻意保持同一套 XDG 布局**（一套布局 = 一套测试）；平台差异靠探测 `/run/user/<uid>` 是否存在吸收，不按操作系统分支。MUST NOT 把 macOS 改成原生 `~/Library/...`
- **daemon 与 CLI MUST 算出同一套路径**：任何依赖进程环境或 cwd 的推导（macOS 的 `$TMPDIR`、未展开的 `~`）都会让 launchd 起的 daemon 与 shell 起的 CLI 得到不同 socket 路径 ⇒ CLI 连不上，`ensure_daemon_running` 再拉起一个无人管理的 daemon，两个 supervisor 写同一份 `dump.yaml`。MUST NOT 从 `$TMPDIR` 推导任何 pm3 路径
- `$XDG_*` 只在 `pm3 startup` 时读**一次**，冻结进 unit 成为绝对路径 `PM3_{CONFIG,STATE,RUNTIME,DATA}_DIR`：`host_pm3_env()` 只过滤 `PM3_` 前缀，launchd/systemd 起的 daemon 看不到操作者 shell 里的 `XDG_STATE_HOME`。pm3 内部只认 `PM3_*`

## 测试与覆盖率

- 异常通知（`pm3.notify`）缺省即启用 ⇒ 测试用 config MUST 显式写 `notify` 段：lib fixture 写 `enabled: false`，e2e 把两个 program 指向 home 下的替身 `notifier`（不存在时只记 warn），否则跑测试会真弹桌面通知
- 禁用覆盖率逃逸手段，见 `arch_tests/AGENTS.md`；门禁与工具链见 `dev_scripts/AGENTS.md`；测试替身脚本见 `frameworks/AGENTS.md`
- 测试跑在 cargo-nextest 上，每个测试独立进程
- 日志宏只在已启用时才求值参数 ⇒ 各 lib 测试二进制 MUST 经 `ctor` 装 `test_trace`（全级别、只求值不输出），e2e 的 config MUST 用 `log_level: "trace"`
- 同一函数在 lib 测试二进制与 `pm3` 二进制各有一份覆盖记录：line 与 branch 按合并计，region 只取覆盖最多的那一份 ⇒ 两份互补不算数，补测试要让同一份覆盖全部 region（`?` 的错误返回最常漏，通常补 lib 单测）；只有单测能走到、生产路径不可达的分支 MUST 删掉，而不是补单测
- 泛型函数的 region 按每个实例拆分统计 ⇒ 需要满覆盖的逻辑 MUST 写成非泛型函数

## 构建环境：通用

- MUST NOT 在本机用 `--target x86_64-unknown-linux-gnu` 编译或 clippy：unix 侧只在 macOS/Linux 真机上验证
- `just install` MUST 自行解析真机 config（`PM3_CONFIG_DIR` → `$XDG_CONFIG_HOME/pm3` → `~/.pm3`），MUST NOT 硬写 `--config config.yaml`：仓内那份的根全为空，会让新 daemon 改用推导出的 XDG 布局、找不到既有 `dump.yaml` 与服务文件 ⇒ 在跑的服务全部变成孤儿。三处都找不到才视为全新机器，由 `pm3 install` 在 XDG 路径写入内嵌的默认 config（`adapters::DEFAULT_CONFIG`）

## 构建环境：macOS

- Xcode 大版本升级后 `IDEXcodeVersionForAgreedToGMLicense` 作废，`cc` 以 exit 69 拒绝链接。症状伪装成「依赖更新引入了坏 crate」：只编 lib/test 不链接，一路绿灯，直到编 bin 或带 build script/cdylib 的依赖才炸。pm3 只需 linker 与 SDK ⇒ 用 `DEVELOPER_DIR=/Library/Developer/CommandLineTools`（免 sudo、只影响当次）或 `sudo xcode-select -s /Library/Developer/CommandLineTools`（永久）；`sudo xcodebuild -license accept` 也行，但每次升级 Xcode 都要重跑
- ld 自动加的 ad-hoc 签名在 TCC 眼里按 cdhash 记账 ⇒ 任何 rebuild 后 `just install` 都静默吊销既有授权（含完全磁盘访问，设置面板勾选仍在但对新二进制无效），被管服务访问云盘/文档目录时弹窗反复出现且归账到 daemon ⇒ `just install` 与 release CI MUST 用同一把 `pm3-local` 自签证书（`just signing-identity` 生成并导入 login keychain，CI 侧配 secrets `PM3_CODESIGN_P12`/`PM3_CODESIGN_P12_PASSWORD`）签成稳定身份；本机与 CI 各生成一把同名证书 = 两个身份，授权照样失效

## 构建环境：Linux

- Ubuntu 24.04+ 默认 `kernel.apparmor_restrict_unprivileged_userns=1`，只装 bubblewrap 不够，bwrap 报 `setting up uid map: Permission denied` ⇒ 被管服务起不来，沙箱 e2e 只表现为「日志里等不到 done」。处理步骤见 `README.md` 的「平台准备」

## 构建环境：Windows

- `windows-e2e` 不在 release 的 `needs` 里 ⇒ 红叉不影响产物。CI runner 是管理员 ⇒ 只有非管理员才触发的权限缺陷（如 schtasks 缺 `UserId`）在 CI 上永远绿，MUST 在本机非管理员账户跑一遍才算验证
- 沙箱 e2e（`frameworks/tests/sandbox_windows.rs`）标了 `#[ignore]`，CI 不跑 ⇒ 改动 Windows 沙箱后 MUST 在 Windows 11 26100.9550 / 26200.9550 或更高的真机上以非管理员账户跑 `cargo nextest run -p frameworks --test sandbox_windows --run-ignored all`
- Bash hook 的 `env -i` 会剥掉 `PROGRAMDATA`/`TMP`/`TEMP`/`USERNAME` ⇒ rustc 找不到 VS，回退到 Git 自带的 GNU `link`（报 `extra operand`）；`link.exe` 把临时文件写到 `C:\WINDOWS`（LNK1104）；schtasks 的 e2e 拿不到账户 ⇒ cargo 命令 MUST 显式传入这四个变量
- rustup default host 为 gnu 时，`rust-toolchain.toml` 的 nightly 会解析到 gnu 工具链 ⇒ MUST `rustup set default-host x86_64-pc-windows-msvc`
