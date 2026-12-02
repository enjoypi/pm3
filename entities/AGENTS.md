# entities：企业业务规则

无 I/O、无 async、无框架依赖（`serde`/`thiserror` 的 derive 除外）。

- `mask_secret` 放在本层而非 presenter：「pm3 从不明文传输凭据」是业务安全不变量，脱敏必须在值离开 `usecases` 之前完成，否则 `describe --json` 打印明文、被拒请求把它记进日志的 `resp`。长度按**字符**计，与截断用同一单位
