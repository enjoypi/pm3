# adapters：格式双向转换与 Port 实现

Controller、Presenter、Gateway、DTO 都在本层；不做业务规则判断，不编排用例。

## 根路径解析

- **XDG 默认值不能写在 yaml 里**：`substitute_env_vars` 不展开嵌套默认值，`${PM3_STATE_DIR:-${XDG_STATE_HOME}/pm3}` 的内层会原样留下 ⇒ 仓内 `config.yaml` 的各根一律留空（`${PM3_STATE_DIR:-}`），推导写在 `paths.rs`
- 设了 `pm3.home`（环境变量或 config）即**单根旧模式**：忽略四个 XDG 变量，所有路径保持原位。e2e 与 `PM3_HOME=/srv/pm3` 的安装都依赖它
- **每个根（含 `resolve_runtime_root`）MUST 经 `expand_home`**：`config/validate.rs` 的 `derivable_root` 接受开头的 `~`，不展开即成相对路径 ⇒ 见根 `AGENTS.md`「daemon 与 CLI MUST 算出同一套路径」
- **`dominant_roots` 排除自身与判断覆盖 MUST 用同一套规范化比较**，相同的根按下标裁决、恰好留一个 ⇒ 否则 `/srv/pm3/` 与 `/srv/pm3` 互相抵消，`unreadable_roots` 变空，受限服务能读 pm3 自己的 state 根，`$TMPDIR` 过度授权检查也失效
- **共享环境放在 config 根，各服务的放在 `cfg_dir`**：共享文件属于 pm3 自身配置。操作者设了 `pm3.cfg_dir` 并把共享文件放到服务文件旁时会被忽略 ⇒ daemon 启动 MUST 调用 `warn_misplaced_global_env`，这条警告是防止所有服务缺值启动的唯一提示

## 运行时文件

- **socket 与 pid 文件 MUST 带 sticky bit**（`write_sweep_proof` / `SWEEP_PROOF_FILE`，0o1600）：XDG 规范允许按 atime 清理 `XDG_RUNTIME_DIR`，pm3 的周期任务都不碰 socket ⇒ 空闲 daemon 的 socket 被删而 daemon 仍持有已删除的 inode ⇒ 下一个 CLI 命令 NotFound，拉起竞争者。sticky 优于定期 touch：无新定时器、无新覆盖 region。副作用正合需要：两个文件都不跨重启存活，正是 usecases 的 `PidTrust` 所假设的
- **`sun_path` 为 104 字节，含 NUL** ⇒ 可绑定的最长路径为 103，故常量拆为 `SUN_PATH_CAPACITY`（104）与 `LONGEST_SOCKET_PATH`（103），比较处不留 `>`/`>=` 的判断余地。实测 macOS 绑 103、拒 104，Linux 绑 107、拒 108，pm3 两边都取更严的值。差一不会报校验错，而是很久之后难以理解的 `bind` 失败

## ps 探测

- **`ps` MUST 在 `TZ=UTC0` 与 `LC_ALL=C` 下运行**（`ps_probe::read_ps`）：`lstart` 既是每个服务的身份令牌，又是开机标记（PID 1），且按调用方时区打印。shell 起的 daemon 继承操作者 `TZ`，launchd/systemd 起的不继承 ⇒ 下一个 daemon 读出的开机时间不同，不信任任何已记录 pid，在原进程旁再拉起全部服务
- **MUST NOT 用 `ps -g` 选进程组**：procps-ng（Linux）的 `-g` 按 *session* 选，而 pm3 的子进程用 `process_group(0)`（setpgid 而非 setsid），sid 永不等于 pgid ⇒ `ps -g <pgid>` 退出 1、stdout 为空，`read_ps` 当作 `NO_SUCH_PROCESS_CODE`，进程组被判为已排空而孙进程仍占着资源。macOS 的 BSD `ps` 恰好把 `-g` 当 pgid，两平台静默分叉，只有 Linux 出错。组成员 MUST 取自 `-A -o pid=,pgid=` 再按 pgid 列过滤
- **测试夹具里的假 `ps` 不能证明真 `ps` 的语义** ⇒ 正确性依赖真实选择器的探测 MUST 另有一个测试：拉起真实进程组并运行主机的 `/bin/ps`

## 沙箱

- **seatbelt 的 `localhost` 指本机全部地址而非仅 lo**（含局域网 IP、`0.0.0.0`），且 `ip` 含 UDP ⇒ `sandbox.listen` MUST 只生成 `(allow network-inbound (local tcp "localhost:<port>"))`：bind/listen 由 `network-inbound` 判定，单写 `network-bind` 无效，`system-socket` 与出站规则都不需要；一旦放行回环出站，服务就能经本机代理（如 `127.0.0.1:7899`）出外网。主机部分只能写 `*` 或 `localhost`，写 IP 报 `host must be * or localhost`
- **`logs_dir` MUST NOT 进默认可写根**：日志 fd 由 daemon 打开后交给服务（`tokio_launcher::build_command`），服务无需写目录；给了就能改写、删除别的服务的日志。`$TMPDIR` 保留，同用户服务共享，文档已写明
- **启动指纹只含字段、不含 sbpl 正文** ⇒ 改 `.sbpl` 后在跑的服务不会自动重启，需手动 `pm3 restart`；指纹里 `network allowed/denied` 与既有字段的拼写 MUST 不变，新字段只在非空时追加到尾部，否则 daemon 交接会重启全部服务（含 sshd）
- **`nc -z` 连接失败时不带 `-v` 不输出原因** ⇒ e2e 断言沙箱拒绝 MUST 用 `nc -v` 并匹配 `Operation not permitted`；只断言「没连上」在离线或无直连外网的机器上恒真
- **Windows 的 MXC MUST 经跳板 `pm3 __sandbox` 调用，不得在 daemon 内直接 spawn**：MXC 用 kill-on-close 的 job 管住服务，持有者退出即杀掉服务，daemon 交接会失效
- **`MxcPolicy` 的字段只增不改，新字段带 serde 默认值**：升级替换二进制后、交接之前，旧 daemon 会用新二进制拉起跳板
- 跳板 MUST 向 MXC 显式传环境与工作目录：不传环境时 MXC 改用用户默认环境，服务变量全丢；环境缺 `SystemRoot` 或 `LOCALAPPDATA` 时 MXC 拒绝启动
- 能力探测 MUST 同时要求 `FilesystemDeniedPaths` 与 `IngressHostLoopbackAllow`：后者缺失时 MXC 不报错，服务照常启动但宿主连不上
- `denied` 路径 MUST NOT 因不存在而丢弃，只有 `readonly` 可以（与 bwrap 的 `--ro-bind-try` 一致）
- `.cargo/config.toml` 的 `MXC_TELEMETRY_COMPONENT_PATH` MUST 为空：否则 mxc-sdk 的 Windows release 构建会向微软上报，运行时关不掉
- 在跑的跳板占用 `pm3.exe` ⇒ 升级把旧文件改名为 `.retired`，仍被占用时依次用 `.retired.1`、`.retired.2`，下次升级清理

## 凭据

- **`sops_timeout_ms` MUST 宽松（默认 30000）**：开机时 `YamlDumpStore::load` 经 `join_all` 并发 rejoin ⇒ 多个 sops 同时冷启动，实测每次开机都超过 5000ms（平时 0.06s）。`sops_identity_file` 为空时超时被当作「未配置身份」吞成 `Sealed`，服务不带密钥启动，自动重启复用 `record.spec` 不重新解密 ⇒ 一直失败到手动 `pm3 restart`；全局 env 被吞后存进 `SpecSource.global_env`，只能重启 daemon。MUST NOT 改为让 `Stalled` 报错：rejoin 遇 `EncFile` 错误 ⇒ `DumpError::Unreadable`，整个接管失败

## 通知

- **macOS 的 `osascript` 通知归账到「脚本编辑器」，且不论是否显示都返回 0** ⇒ daemon 日志里 `pm3.notification.sent` 不代表用户看到了：未授权时静默丢弃，「显示预览」为「默认」且全局不是「始终」时只弹不带正文的空通知。真机授权步骤见 `README.md` 的「平台准备」

## 平台与文件系统

- **schtasks 的 `LogonTrigger` 与 `Principal` MUST 带 `<UserId>`**：不带即「任意用户登录」，只有管理员能注册 ⇒ 普通账户 `pm3 startup` 报 `拒绝访问`（CI 为何不暴露见根 `AGENTS.md` 的 Windows 节）。`schtasks /Create` 的 `/RU` 无效；账户取自 `USERNAME`，经 `UnitSpec.account` 传入
- **tmpfs 上对目录 `lseek(SEEK_END)` 返回 `EINVAL`**（ext4 上成功，到读时才报 `EISDIR`）⇒ 打开日志后的 seek MUST 走错误返回而非 `expect`；以目录充当「读不了的日志」的用例 MUST 建在 `target/` 下（`disk_dir`），否则 `/tmp` 为 tmpfs 的机器上读失败分支永远不覆盖；seek 失败由 FIFO 用例覆盖（任何文件系统都返回 `ESPIPE`）
