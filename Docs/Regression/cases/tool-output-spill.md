# tool-output-spill

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-9765dc7ecbf322f6.8fa97432c2729313 小输出也先写盘

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 调用 `run_command` 执行一条输出只有 `ok` 的命令
- **THEN** spill 目录里 SHALL 出现一个文件，其字节与命令 stdout 完全相同（不做换行规范化）

### S-2bdde991b2934d87.60e9d2dd351bcbf5 web_fetch 抓到的正文也先写盘

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 调用 `web_fetch` 抓回一段正文（无论长短）
- **THEN** 本上下文的 spill 目录里 SHALL 出现一个 `<序号>-content.txt`，其字节与抓取返回的完整正文一致（不做换行规范化），且模型可见正文短于阈值时 SHALL 就是这段全文

### S-d7ba0121b15a94a2.1a0525c8c530f474 load_skill 返回的文件内容也先写盘

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 调用 `load_skill` 加载一段内容（无论长短）
- **THEN** 本上下文的 spill 目录里 SHALL 出现一个 `<序号>-skill.txt`，其字节与切除 frontmatter 后的正文（或附属文件全文）逐字节一致，短内容时模型可见文本 SHALL 就是全文

### S-fa62e0c7dfa662b7.3189035e1270d61c 销毁上下文时清理

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 一个产生过 3 次工具输出的上下文被 `dispose_context`
- **THEN** 该上下文的 spill 目录 SHALL 不存在了，别的上下文的 spill 目录 SHALL 不受影响

### S-987e750be18a40d2.bc0d9110c6b2fbd7 两个名字只在非保留字符上不同时不共用目录

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 两个上下文分别叫 `会话甲` 与 `会话乙`
- **THEN** 它们各自的 spill 目录 SHALL 是两个不同的目录，且目录名能唯一还原成原始名字

### S-194f1bfc8e34699b.18c1664bbd64f184 只差大小写的两个名字不共用目录

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 两个上下文分别叫 `Agent-7` 与 `agent-7`
- **THEN** 它们各自的 spill 目录 SHALL 是两个不同的目录（Windows 文件系统不区分大小写，所以大写字母必须被编码掉）

### S-5ad0df1c203f669e.357238af4ad0c571 名字里的 `..` 不会跑出根目录

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 上下文名字是 `..`
- **THEN** 它的 spill 目录 SHALL 仍在 spill 根目录之内，`read_spill` 能正常读回它的文件

### S-ba08685e04c66a79.dc457d112ba902fc 序号按上下文自增

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 上下文 `甲` 先跑一次 `run_command`，上下文 `乙` 再跑一次
- **THEN** 两个上下文各自的第一条输出 SHALL 都叫 `000001-…`（各自的目录里从 1 开始），互不影响

### S-23e8fc2aa1338a88.50c953b8c9b8df4a 同一上下文并发也不会撞序号

**工具输出先落盘（适用范围：`run_command`、`web_fetch` 与 `load_skill`）** · 主规格

- **WHEN** 两个线程在同一句柄上同时执行两条都会产生 spill 的输出（两条 `run_command`，或 `run_command` 与 `web_fetch` 各一）
- **THEN** 两次分配到的序号 SHALL 不同，两份文件 SHALL 分别等于对应的完整输出；不得因原子替换而把后一份盖到前一份上

### S-95333e410e38cd73.4ca39426a818dcf8 短输出直接内联

**按长度决定内联全文还是只给头尾预览** · 主规格

- **WHEN** 一条命令输出 1500 字符（≤ 1000×2）
- **THEN** 结果里的文本 SHALL 等于完整输出，且 SHALL NOT 出现省略量字段以外的任何"省略"提示

### S-c3b19bbf845d144c.da6087dda17a4fdd 长输出头尾各留 1000 字符

**按长度决定内联全文还是只给头尾预览** · 主规格

- **WHEN** 一条命令输出 200000 字节，第 1 行是一条 `error C2065`
- **THEN** 结果里 SHALL 包含头部前 1000 字符（因此第 1 行可见）、SHALL 包含尾部后 1000 字符、SHALL NOT 包含中间部分，且 SHALL 给出引用与省略量

### S-e8c76e7ed66236de.a0770db4d31ec7f7 web_fetch 长正文头尾各留 preview_chars 字符

**按长度决定内联全文还是只给头尾预览** · 主规格

- **WHEN** `web_fetch` 抓回一段长度超过 `preview_chars × 2` 的正文
- **THEN** 模型可见正文 SHALL 含头 `preview_chars` 与尾 `preview_chars` 两段、SHALL NOT 含中间段，并 SHALL 给出引用与省略字节数；模型可见正文 SHALL NOT 再受任何独立的固定字符数硬切（旧的 业务进程侧 2000 硬切废除）

### S-d22d97af5b285d59.a370506c19880aeb load_skill 长正文同样只给头尾

**按长度决定内联全文还是只给头尾预览** · 主规格

- **WHEN** 某技能正文长度超过 `preview_chars × 2`
- **THEN** 模型可见文本 SHALL 含头尾各 `preview_chars` 字符、SHALL NOT 含中间段，并 SHALL 给出引用与省略量

### S-bf5096bd1cb4e3b8.02ce43b1d2b2699e 信封与文件大小对得上

**结果信封必须带量，且量与输入对得上** · 主规格

- **WHEN** 一条命令输出 200000 字节
- **THEN** 信封里的总字节数 SHALL 等于 spill 文件的实际大小，且"省略字节数 + 头尾两段的**原始切片**字节数（`|head| + |tail|`，以 spill 文件字节计，不是消毒后内联文本的字节数）" SHALL 等于该值；伪造一个小一点的总字节数时这条必须红

### S-3d07fe7950a1e4cc.fe8be7f9fcd1ad08 web_fetch 信封与落盘文件对得上

**结果信封必须带量，且量与输入对得上** · 主规格

- **WHEN** `web_fetch` 抓回一段长正文并落了盘
- **THEN** 信封的总字节数 SHALL 等于该 spill 文件的实际大小，省略量 + 头尾两段的原始切片字节数（`|head| + |tail|`，同上一条口径）SHALL 等于总量；把内联文本改成更短而不改信封时这条必须红

### S-591ad56d0bf84057.73d8a5024b9d639c load_skill 信封与落盘文件对得上

**结果信封必须带量，且量与输入对得上** · 主规格

- **WHEN** `load_skill` 返回的长内容落了盘
- **THEN** 信封总字节数 SHALL 等于该 `<序号>-skill.txt` 的实际大小，省略量 + 头尾原始切片字节数（同口径）SHALL 等于总量

### S-62464afb423c96d9.c3d58db52386bfef 取回中段

**引用必须能读回，且只能读 spill 目录里的文件** · 主规格

- **WHEN** 对一份 200000 字节的 spill 引用调用 `read_spill`（offset=50000, limit=1000）
- **THEN** 返回的 1000 字节 SHALL 与 `spill 文件[50000, 51000)` 逐字节相同

### S-215c8524e60ff860.74940deea2f04269 目录外的引用被拒

**引用必须能读回，且只能读 spill 目录里的文件** · 主规格

- **WHEN** `ref` 指向 `~/.aliasagent/config.json`
- **THEN** 返回 SHALL 是 `ok:false`，且错误文本 SHALL 说明引用不在 spill 根目录内

### S-dcfd1436a6f49c07.de58870aebc2566e 其它上下文的引用被拒

**引用必须能读回，且只能读 spill 目录里的文件** · 主规格

- **WHEN** 用乙的句柄读取甲目录下一份合法 spill 文件的绝对路径引用
- **THEN** 返回 SHALL 是 `ok:false`，且 SHALL NOT 返回甲文件内容

### S-9da3672002b4b047.2cb89d7d3bcf4225 引用不存在

**引用必须能读回，且只能读 spill 目录里的文件** · 主规格

- **WHEN** 用一个不存在的引用调用 `read_spill`
- **THEN** 返回 SHALL 是 `ok:false` 且带错误原因

### S-da3a280649f427c4.21d166c77bf33f8e 磁盘不可写且输出超限

**写盘失败必须可见** · 主规格

- **WHEN** spill 目录不可写、而命令输出超过预览阈值
- **THEN** 结果 SHALL 是 `ok:false` 并含写盘失败原因，SHALL NOT 只返回尾部一段内容冒充完整结果

### S-f58d8d5f3f439014.585f48ba9ed4c427 磁盘不可写且 web_fetch 正文超限

**写盘失败必须可见** · 主规格

- **WHEN** spill 目录不可写、而 `web_fetch` 抓回的正文超过预览阈值
- **THEN** 结果 SHALL 是 `ok:false` 并含写盘失败原因（目录与系统报错），SHALL NOT 只给头尾预览冒充完整正文

### S-42a86e72992426ee.23c10d65073cd1af 磁盘不可写且 load_skill 内容超限

**写盘失败必须可见** · 主规格

- **WHEN** spill 目录不可写、而 `load_skill` 要返回的内容超过预览阈值
- **THEN** 结果 SHALL 是 `ok:false` 并含写盘失败原因，SHALL NOT 只给头尾预览冒充完整内容

### S-8cd3cc631dd20a54.426f19faed69d6f1 三个工具共用同一形状

**交付形状实现只此一份** · 主规格

- **WHEN** 检索共享实现（头尾切片 + 省略说明拼装）的调用点
- **THEN** 该实现 SHALL 只在 `sidecar/src/spill.cpp` 定义一处；`shape_stream` 的调用点 SHALL 恰四处——`command_tool.cpp` 两处（stdout/stderr）、`web_fetch.cpp` 的形状包装函数（`web_fetch_shape_success_result`）内一处、`skill_tool.cpp` 内一处；`web_fetch_impl` 的两个成功出口（crawl4ai 的 `return parsed.dump()` 前与 curl 的 `return result.dump()` 前）SHALL 各调一次该包装（包装调用点恰两处）；SHALL NOT 有第二份复制体，漏接任何一个出口 SHALL 被上述计数抓住

### S-850dab991adb8e8f.70fb1024da4aeece 搬运不改变 run_command 行为

**交付形状实现只此一份** · 主规格

- **WHEN** `shape_stream` 被提升为共享实现后运行 `run_command` 的既有 spill 测试（tag `[spill]`）
- **THEN** 这些用例 SHALL 全绿；任何一条红都说明搬运改变了既有语义

### S-dd1fb1274a6d4965.cef86813f5fb851a 运行中可读已写部分

**运行中的 spill 文件可增量读回** · 主规格

- **WHEN** 一个后台 job 正在产出输出，`read_spill` 读其 spill 文件
- **THEN** SHALL 返回当前已写入的字节，不报错、不要求 job 结束

### S-a8f2b543c5fc576b.a13b84be56ac1004 结束后是完整输出

**运行中的 spill 文件可增量读回** · 主规格

- **WHEN** job 结束后再读同一 spill 文件全文
- **THEN** SHALL 等于该 job 的完整输出字节（与同步落盘同一套写入规则）

### S-ecd5729ce9002b06.9eaa51952e5a20ed Long group spill path preserves full read_spill hint

**Unbounded spill guidance paths, overflow-safe out-of-range rejection, and streaming range reads** · 主规格

- **WHEN** a spill file path exceeds 256 bytes (such as a group-scoped session directory under a long user profile path)
- **THEN** the generated `how` hint contains the complete, untruncated file path and offset parameters.

### S-26403dd28aaf21d9.dec0a52cfa07811e Overflowing offset or limit is rejected as out-of-range without UB

**Unbounded spill guidance paths, overflow-safe out-of-range rejection, and streaming range reads** · 主规格

- **WHEN** `read_spill` is called with `offset` near `INT64_MAX` and a positive `limit`, or `preview_chars` near `INT64_MAX`
- **THEN** bounds arithmetic uses overflow-safe unsigned checks and returns `ok: false` with an explicit out-of-range error without undefined behavior, silent clamping, or loading the entire file into memory.

### S-011a6621ce286ce0.ded2c706cada8316 Sequential `read_spill` returns `next_offset` until EOF

**`read_spill` provides deterministic UTF-8 continuation offsets** · harden-coding-tools-and-group-markdown (ADDED)

- **WHEN** a caller reads a multi-chunk UTF-8 spill file via `read_spill(ref, offset, limit)`
- **THEN** partial reads return `ok: true` with `next_offset = offset + bytes_read`, and the final read reaching `total_bytes` returns `next_offset: null`

### S-b1719ea365be7db9.9ee07f0805ea50ca Mid-character UTF-8 cut returns `nearest_valid_offset`

**`read_spill` provides deterministic UTF-8 continuation offsets** · harden-coding-tools-and-group-markdown (ADDED)

- **WHEN** `read_spill` is invoked with an `offset` or `offset + limit` landing inside a multi-byte UTF-8 sequence (e.g. a 3-byte Chinese character)
- **THEN** `read_spill` returns `ok: false` with a descriptive error and integer `nearest_valid_offset` at a valid UTF-8 character boundary so the next call succeeds without guessing
