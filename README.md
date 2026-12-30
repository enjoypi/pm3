# pm3

带严格沙箱隔离的极简 pm2。

## 安装

```sh
curl -fsSL https://raw.githubusercontent.com/enjoypi/pm3/main/install.sh | sh
```

Windows（PowerShell）：

```powershell
irm https://raw.githubusercontent.com/enjoypi/pm3/main/install.ps1 | iex
```

预编译产物支持 macOS arm64、Linux x86_64/aarch64、Windows x86_64；其余平台用 `cargo install --git https://github.com/enjoypi/pm3 --bin pm3`。

升级：`pm3 install [新二进制]`。它会备份当前程序、自启配置与 pm3 配置到 `<data>/install-backups/<旧版本号>`，换上新程序并确认全部服务已被接管。回滚即把这三样从备份目录取回。

### 平台准备

- Linux：安装 `bubblewrap`。Ubuntu 24.04+ 还需给 `/usr/bin/bwrap` 加带 `userns,` 的 AppArmor profile（`/etc/apparmor.d/bwrap`，`flags=(unconfined)`），再执行 `sudo apparmor_parser -r /etc/apparmor.d/bwrap`
- macOS：要看到失败通知，在「系统设置 → 通知 → 脚本编辑器」允许通知，并把「显示预览」设为「始终」
- Windows：沙箱用系统自带的 ProcessContainer，须 Windows 11 26100.9550 / 26200.9550 或更高；更早的系统只能用 `danger-full-access`。自行编译须克隆仓库后在仓内执行 `cargo +stable build --release -p frameworks`；`cargo install --git` 不读仓内配置，产物会向微软上报沙箱遥测

## 命令

```sh
pm3 start --name web [选项] <程序> <参数...>
pm3 start <服务文件>
pm3 list                       # 别名 l ls ps status
pm3 describe web               # 别名 desc info show；--json
pm3 restart|stop|delete|reset web
pm3 stop|restart|delete|reset all
pm3 logs web                   # -n 行数，--nostream 不跟随，--err 看 stderr，--all 合并，--clear 清空
pm3 config check               # 校验 pm3 自身配置
pm3 config show                # 打印替换占位符后的最终配置
pm3 startup [--status] [--dry-run]
pm3 unstartup [--dry-run]
pm3 shutdown [--with-services]
pm3 completion <SHELL>
```

- pm3 的选项必须写在程序之前，程序之后的都属于程序
- `all` 是保留名，不能用作服务名；服务名也不能以 `.enc` 结尾
- `restart` 会重新读取服务配置与 `.env`
- `shutdown` 默认只停 daemon，服务继续运行并由下一个 daemon 接管
- 目标服务文件已存在且内容不同时，`start` 显示差异并拒绝覆盖，加 `-f`/`--force` 才写入

### `start` 选项

| 选项 | 含义 |
|---|---|
| `--cwd DIR` | 工作目录，默认为该服务自己的目录 |
| `--cron EXPR` | 5 段 cron，别名 `--cron-restart` |
| `--no-autorestart` | 退出后不重启 |
| `--network` | 允许联网 |
| `--writable-dir DIR` | 追加可写目录，可重复 |
| `--readable-dir DIR` | 追加可读目录，可重复 |
| `--max-memory-restart 300M` | 常驻内存超限即重启 |
| `--ready-exec CMD` | 就绪检查：执行命令，退出码 0 为就绪 |
| `--ready-tcp HOST:PORT` | 就绪检查：能连上即就绪 |
| `--listen-timeout MS` | 就绪总时限，默认 30000 |
| `--stop-exit-codes CODE` | 视为正常停止的退出码，可重复 |

## 服务文件

每个服务一个 `<cfg>/<服务名>.yaml`，可手改；家目录写 `${HOME}`，程序写裸名。

```yaml
apps:
  - name: web
    script: myserver
    args: ["--port", "8080", "--data", "${PM3_SERVICE_CWD}"]
    depends_on: [db]
    autorestart: true
    schedule: "~ 8,20 * * *"
    max_memory: 300M
    ready_probe:
      tcp: "127.0.0.1:8080"
    liveness_tcp: "127.0.0.1:8080"
    priority: background
    sandbox:
      mode: workspace-write
      read: minimal
      network: false
      listen: [8080]
      writable_roots: []
      readable_roots: []
```

- `${PM3_SERVICE_CWD}`：替换为该服务的工作目录
- `sandbox.mode`：`workspace-write`（默认）、`read-only` 或 `danger-full-access`（关闭沙箱，用于 sshd 等自带沙箱的程序）
- `sandbox.read`：`minimal`（默认，只读系统目录、程序自身与工作目录）或 `full`（Windows 不支持）
- `sandbox.listen`：只监听本机的 TCP 端口，仅 macOS；须保持 `network: false`，且程序应自行绑定 `127.0.0.1`
- `liveness_tcp`：在线期间持续探测，连续失败次数达到 `pm3.liveness_failure_threshold` 即重启
- 重启策略：`min_uptime_ms`、`max_restarts`、`restart_delay_ms`、`max_restart_delay_ms`（退避上限，默认 15000；`restart_delay_ms: 0` 为不退避）
- `priority`（仅 macOS）：`background`（默认）、`standard` 或 `interactive`，覆盖服务启动的全部后代，下次重启生效
- `self_responsible: true`（仅 macOS，须 `danger-full-access`）：隐私权限按该服务自身程序判定，下次重启生效。`script` 须直接写需要授权的程序，不能用 `sh -c 'exec …'` 包一层，否则权限会授给 `/bin/sh`
- 不接受 `env` 字段，环境变量写在 `.env` 里

### 沙箱默认可写目录

`workspace-write` 默认可写：工作目录、daemon 的 `$TMPDIR`（落在 pm3 自身目录内时不给），再加 `writable_roots`。日志目录不可写，日志由 daemon 打开后交给服务。`$TMPDIR` 由同一用户的全部服务共享，私密文件写工作目录。

### Windows 沙箱差异

- 不支持 `sandbox.listen` 与 `read: full`；服务要监听端口须设 `network: true`，这会放开全部网络
- 程序须为本机盘符下的绝对路径，不支持网络共享；`.bat`、`.cmd` 须写成 `cmd.exe` 加参数 `/c`
- 程序同目录的 DLL 与资源不会自动可读，须把该目录写进 `readable_roots`
- `.env` 未声明 `TEMP`、`TMP` 时，两者指向 `<工作目录>\.tmp`；`read-only` 服务没有临时目录
- 主进程退出后，它留下的后台子进程一并终止
- 每个受限服务另有一个 pm3 进程看护，内存计入该服务的 `max_memory`

### cron 随机语法

`~` 为该字段取随机值，`a~b` 在区间内随机，`a~b/n` 在区间内按步长随机。随机值在一个周期内固定，周期取最粗随机字段的上一级：随机分钟对应小时，随机小时对应天，随机星期对应周，随机日期对应月，随机月份对应年。例如 `~ 8,20 * * *` 每天恰好跑两次，每次分钟不同。星期字段 `0` 与 `7` 都表示周日，随机时周日不会多一倍概率。

到点按墙钟判定，至多每 `pm3.timer_recheck_ms`（默认 30000）复核一次：睡眠中错过的触发在唤醒后补跑一次；时钟回拨不会重跑已触发的周期。`ls`、`describe` 的时间按执行命令者的 `TZ` 显示。

## 环境变量与凭据

- `<cfg>/<服务名>.env`：每行 `KEY=VALUE`，`#` 开头为注释。pm3 另外注入 `HOME`，`.env` 中声明的 `HOME` 优先
- 值中的 `$HOME`、`${HOME}` 会被展开，其余 `$` 原样保留；用单引号包住的值整体原样保留
- `<config 根>/pm3.env`：所有服务共享的环境
- `<cfg>/<服务名>.enc.yaml`：sops 加密的凭据，存在时整体取代 `.env`。须在 pm3 配置里设 `sops_identity_file`，未设置则退回 `.env` 并标记该服务。解密后的值原样交给服务，只展开 `$HOME`
- `pm3 describe` 显示凭据来源：`plain (2 values)`、`encrypted (3 values)`、`encrypted, not opened (0 values)`

## pm3 配置

`<config 根>/config.yaml`，常用字段：

| 字段 | 含义 |
|---|---|
| `pm3.home` / `cfg_dir` / `state_dir` / `runtime_dir` / `data_dir` | 覆盖各目录；设了 `home` 即全部放在该单一目录下 |
| `pm3.search_path` | 服务查找程序的路径，不继承 shell 的 `PATH` |
| `pm3.notify.enabled` / `cooldown_ms` / `title` / `messages` | 失败通知开关、冷却（默认一小时）与文案 |
| `pm3.service.max_tasks` | 自启配置中 pm3 与全部服务的进程数上限 |
| `pm3.service.cpu_quota_percent` | CPU 配额，仅 Linux，0 为不限 |
| `pm3.sops_identity_file` | sops 解密身份 |
| `pm3.timer_recheck_ms` | 定时器按墙钟复核到期的间隔，默认 30000 |
| `pm3.log_rotate_max_bytes` | 单个服务日志超过此字节数即轮转，只留一份 `.1` 备份；默认配置为 104857600（100 MiB），0 为不轮转 |

### 遥测导出

daemon 可将自身的 logs、traces、metrics 以 OTLP/HTTP 发往 OpenTelemetry Collector。事件、span、指标的清单见 `docs/telemetry.md`。

| 字段（`telemetry.otlp` 下） | 默认 | 含义 |
|---|---|---|
| `endpoint` | 空 | Collector 基地址，如 `http://localhost:4318`；自动追加 `/v1/logs`、`/v1/traces`、`/v1/metrics`；为空则不导出 |
| `compression` | `none` | 可选 `gzip` |
| `certificate` | 空 | 校验 Collector 的 CA 证书（PEM）；为空则只信任内置的 Mozilla 根证书，不读系统证书库 |
| `client_certificate` / `client_key` | 空 | 双向 TLS 的客户端证书与私钥（PEM）；Windows 的私钥须为 PKCS#8 |
| `timeout_ms` | 10000 | 单批的发送总时限，含重试 |
| `flush_timeout_ms` | 2000 | daemon 退出时发送剩余数据的时限 |
| `metric_interval_ms` | 60000 | 指标的采样与发送间隔 |
| `temporality` | `cumulative` | 可选 `delta`、`lowmemory` |
| `histogram_aggregation` | `explicit_bucket_histogram` | 可选 `base2_exponential_bucket_histogram` |
| `logs` / `traces` / `metrics` | 空 | 按信号覆盖 `endpoint` 至 `max_response_bytes` 各项；此处的 `endpoint` 原样使用，设为 `""` 则不导出该信号 |

- 请求头写在 `<config 根>/pm3-otlp.env`，或 sops 加密的 `pm3-otlp.enc.yaml`：键为 `OTEL_EXPORTER_OTLP_HEADERS` 或 `OTEL_EXPORTER_OTLP_<LOGS|TRACES|METRICS>_HEADERS`，值为 `k=v,k2=v2`
- 不含 CLI 的日志与服务的 stdout、stderr；`pm3.log` 照常写入
- 接收端不可用时重试，超过 `timeout_ms` 的那批不再补发。Collector 由 pm3 托管时，把 `timeout_ms` 调到大于它的启动耗时，否则丢失开机日志
- 导出配置有误（如证书读不出）时只记录错误并停止导出，daemon 照常运行
- 不经代理
- 进程环境中的 `OTEL_EXPORTER_OTLP_*` 不生效，例外：`compression` 为 `none` 时会采用 `OTEL_EXPORTER_OTLP_COMPRESSION`；`OTEL_RESOURCE_ATTRIBUTES`、`OTEL_BLRP_*`、`OTEL_BSP_*` 生效
- Windows 以强制结束的方式停止 daemon，尚未发送的数据会丢失

## 文件位置

| 位置 | 内容 |
|---|---|
| `~/.config/pm3`（`$XDG_CONFIG_HOME/pm3`） | `config.yaml`、`pm3.env`、`pm3-otlp.env`、服务文件及其 `.env`/`.enc.yaml` |
| `~/.local/state/pm3`（`$XDG_STATE_HOME/pm3`） | 运行状态 `dump.yaml`、日志、各服务工作目录 |
| `$XDG_RUNTIME_DIR/pm3` | socket、pid 文件；无此变量时用 `/run/user/<uid>/pm3`，再退回 state 目录下的 `run` |
| `~/.local/share/pm3`（`$XDG_DATA_HOME/pm3`） | 升级备份 `install-backups` |

`pm3 startup` 执行时确定这些目录并写进自启配置；之后修改 `XDG_*` 须重新执行 `pm3 startup`。
