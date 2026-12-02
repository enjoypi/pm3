pm3：带严格沙箱隔离的极简 pm2。同一个二进制既是 CLI 又是常驻 daemon，经 unix socket（Windows 为命名管道）通信。AGENTS.md 只记坑：跨层的放这里，单层的下沉到各 crate 的 AGENTS.md。

## 项目差异（其余见 `~/.agents/AGENTS.md`）

1. 存储与日志时间用 UTC；面向人展示时标注时区（如 2026-07-17 09:20:09 UTC+8）并支持 TZ 环境变量
2. 输出 debug 级结构化日志（request_id、feature、user、action、req、resp 等），供 AI 分析
3. 多轮改动合并为一个 git commit；commit message 少于 64 个 UTF-8 字符；TASK-ID 由用户提供或取自最近 git log，没有则留空

## 目录布局

- **macOS 与 Linux 刻意保持同一套 XDG 布局**（一套布局 = 一套测试）；平台差异靠探测 `/run/user/<uid>` 是否存在吸收，不按操作系统分支。MUST NOT 把 macOS 改成原生 `~/Library/...`
- **MUST NOT 从 macOS 的 `$TMPDIR` 推导任何 pm3 路径**：launchd 起的 daemon 有它，shell 起的 CLI 没有 ⇒ 两边算出不同的 socket 路径 ⇒ CLI 连不上，`ensure_daemon_running` 再拉起一个无人管理的 daemon，两个 supervisor 写同一份 `dump.yaml`
- `$XDG_*` 只在 `pm3 startup` 时读**一次**，冻结进 unit 成为绝对路径 `PM3_{CONFIG,STATE,RUNTIME,DATA}_DIR`：`host_pm3_env()` 只过滤 `PM3_` 前缀，launchd/systemd 起的 daemon 看不到操作者 shell 里的 `XDG_STATE_HOME`。pm3 内部只认 `PM3_*`

## 测试与覆盖率

- 异常通知（`pm3.notify`）缺省即启用 ⇒ 测试用 config MUST 显式写 `notify` 段：lib fixture 写 `enabled: false`，e2e 把两个 program 指向 home 下的替身 `notifier`（不存在时只记 warn），否则跑测试会真弹桌面通知
- 测试替身 MUST NOT 每个用例新写可执行脚本，原因与做法见 `frameworks/AGENTS.md`
- 禁用覆盖率逃逸手段，规则与理由见 `arch_tests/AGENTS.md`；门禁细节见 `dev_scripts/AGENTS.md`
- 测试跑在 cargo-nextest 上，每个测试独立进程
- tracing 的 `log` 特性 MUST 保持关闭：开启后每个日志宏多展开一份「无订阅者时转发给 log crate」的分支，复用同一批字面量且永不执行 ⇒ 所有日志参数行恒为 0。axum 的默认特性会开启它 ⇒ axum MUST 关闭默认特性并显式列出其余特性
- 日志宏只在已启用时才求值参数 ⇒ 各 lib 测试二进制 MUST 经 `ctor` 装 `test_trace`（全级别、只求值不输出），e2e 的 config MUST 用 `log_level: "trace"`
- 同一函数在 lib 测试二进制与 `pm3` 二进制各有一份覆盖记录：line 与 branch 按合并计，region 只取覆盖最多的那一份 ⇒ 两份互补不算数，补测试要让同一份覆盖全部 region（`?` 的错误返回最常漏，通常补 lib 单测）；只有单测能走到、生产路径不可达的分支 MUST 删掉，而不是补单测

## 构建环境：通用

- MUST NOT 在本机用 `--target x86_64-unknown-linux-gnu` 编译或 clippy：unix 侧只在 macOS/Linux 真机上验证
- `just install` MUST 自行解析真机 config（`PM3_CONFIG_DIR` → `$XDG_CONFIG_HOME/pm3` → `~/.pm3`），MUST NOT 硬写 `--config config.yaml`：仓内那份的根全为空，装上去会让机器直接跳到推导出的 XDG 布局，而 `dump.yaml` 与服务文件还在旧位置 ⇒ 新 daemon 接管不到任何服务，在跑的服务全部变成孤儿。三处都找不到才视为全新机器，由 `pm3 install` 在 XDG 路径写入内嵌的默认 config（`adapters::DEFAULT_CONFIG`）

## 构建环境：macOS

- Xcode 大版本升级后 `IDEXcodeVersionForAgreedToGMLicense` 作废，`cc` 以 exit 69 拒绝链接。症状伪装成「依赖更新引入了坏 crate」：只编 lib/test 不链接，一路绿灯，直到编 bin 或带 build script/cdylib 的依赖才炸。pm3 只需 linker 与 SDK ⇒ 用 `DEVELOPER_DIR=/Library/Developer/CommandLineTools`（免 sudo、只影响当次）或 `sudo xcode-select -s /Library/Developer/CommandLineTools`（永久）；`sudo xcodebuild -license accept` 也行，但每次升级 Xcode 都要重跑
- ld 自动加的 ad-hoc 签名在 TCC 眼里按 cdhash 记账 ⇒ 任何 rebuild 后 `just install` 都静默吊销既有授权（含完全磁盘访问，设置面板勾选仍在但对新二进制无效），被管服务访问云盘/文档目录时弹窗反复出现且归账到 daemon ⇒ `just install` 与 release CI MUST 用同一把 `pm3-local` 自签证书（`just signing-identity` 生成并导入 login keychain，CI 侧配 secrets `PM3_CODESIGN_P12`/`PM3_CODESIGN_P12_PASSWORD`）签成稳定身份；本机与 CI 各生成一把同名证书 = 两个身份，授权照样失效
- `osascript` 发出的通知归账到「脚本编辑器」，且不论是否显示都返回 0 ⇒ daemon 日志里 `action: notify` 成功不代表用户看到了。真机 MUST 先在「系统设置 → 通知 → 脚本编辑器」允许通知并把「显示预览」设为「始终」：未授权时静默丢弃，预览为「默认」且全局不是「始终」时只弹不带正文的空通知

## 构建环境：Linux

- Ubuntu 24.04+ 默认 `kernel.apparmor_restrict_unprivileged_userns=1`，只装 bubblewrap 不够，bwrap 报 `setting up uid map: Permission denied` ⇒ 被管服务起不来，沙箱 e2e 只表现为「日志里等不到 done」。MUST 给 `/usr/bin/bwrap` 加带 `userns,` 的 AppArmor profile（`/etc/apparmor.d/bwrap`，`flags=(unconfined)`）并 `apparmor_parser -r`

## 构建环境：Windows

- `windows-e2e` 不在 release 的 `needs` 里 ⇒ 红叉不影响产物。CI runner 是管理员 ⇒ 只有非管理员才触发的权限缺陷（如 schtasks 缺 `UserId`）在 CI 上永远绿，MUST 在本机非管理员账户跑一遍才算验证
- Bash hook 的 `env -i` 会剥掉 `PROGRAMDATA`/`TMP`/`TEMP`/`USERNAME` ⇒ rustc 找不到 VS，回退到 Git 自带的 GNU `link`（报 `extra operand`）；`link.exe` 把临时文件写到 `C:\WINDOWS`（LNK1104）；schtasks 的 e2e 拿不到账户 ⇒ cargo 命令 MUST 显式传入这四个变量
- rustup default host 为 gnu 时，`rust-toolchain.toml` 的 nightly 会解析到 gnu 工具链 ⇒ MUST `rustup set default-host x86_64-pc-windows-msvc`
