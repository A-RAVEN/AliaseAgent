# context-handle

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-f3c8e67c17225b94.be047615400952a7 创建结果包含句柄与是否新建

**每份上下文独立持有执行状态** · 主规格

- **WHEN** 首次用 `agent-7` 创建上下文，随后再次用同名创建
- **THEN** 两次返回的 `handle` SHALL 都是 `agent-7`，第一次 `created` 为真、第二次为假，第二次 SHALL 保留第一次的状态

### S-4de1d71e1017e937.5020a87f8e378df2 空名字、保留名与销毁中的同名创建被拒

**每份上下文独立持有执行状态** · 主规格

- **WHEN** 用空字符串、`no-session`、`_it_x` 创建，或在一个同名上下文尚未销毁完成时再次创建
- **THEN** 分别返回 `empty_context` / `reserved_context` / `reserved_context` / `context_disposing`，SHALL NOT 建出新上下文

### S-400e4b618f82e267.caadb434b61711b6 句柄不要求等于会话 id

**每份上下文独立持有执行状态** · 主规格

- **WHEN** 用不与任何会话 id 相同的名字创建上下文并调用工具
- **THEN** 调用 SHALL 成功，名字 SHALL NOT 被当作会话 id 查询

### S-a4cccc65cdc9a4c1.8a737695908d66fd 同上下文两个线程同时读不同文件

**结果返回按调用线程隔离** · 主规格

- **WHEN** 两个 OS 线程用同一句柄分别读文件 A 与文件 B
- **THEN** 两边各自复制到的内容 SHALL 分别等于 A 与 B；把线程本地缓冲改回每上下文一份或进程级一份时，该场景 SHALL 能检出覆盖

### S-ee2a9155190bff5c.55a8fcb928c73621 没建就调用

**未知句柄必须报错，不许隐式创建** · 主规格

- **WHEN** 用 `never-created` 这个从未登记过的名字调 `read_file`
- **THEN** 返回 SHALL 是 `ok:false`、`code` SHALL 等于 `unknown_context`，且随后用同一个名字调 `create_context` 得到的 SHALL 是一份全新上下文（结果缓冲里没有上一次调用的残留）

### S-274960437d0fd97b.589618673d7b8241 销了之后再用同一个句柄

**未知句柄必须报错，不许隐式创建** · 主规格

- **WHEN** 建一个上下文、调一次工具、`dispose_context` 掉它，然后用同一个句柄再调一次工具
- **THEN** 返回 SHALL 是 `ok:false` 且 `code` SHALL 等于 `unknown_context`

### S-47822c85633d182d.76d74b1234a6be8a send_message 的未知句柄不进入队列

**未知句柄必须报错，不许隐式创建** · 主规格

- **WHEN** 用未登记句柄调用 `send_message`
- **THEN** 返回值 SHALL 为负，`on_done` SHALL 收到 `unknown_context`，且 SHALL NOT 发起 HTTP 请求

### S-5a75d9b2f7feda29.e553d03d74456300 set_workspace 的未知句柄不伪装成功

**未知句柄必须报错，不许隐式创建** · 主规格

- **WHEN** 用未登记句柄调用 `set_workspace` 并给一个合法目录
- **THEN** 返回 SHALL 是含 `unknown_context` 的非空错误文本，SHALL NOT 返回表示成功的空串，也 SHALL NOT 为它隐式建上下文

### S-c815a219b28d6498.eb8e990d52470ea0 取消后长时间没有 done

**取消失败不得伪造 done** · 主规格

- **WHEN** 取消请求后经过桥既有的兜底等待仍没有收到 done
- **THEN** 等待方收到错误而不是假的模型完成；该句柄后续调用返回 `context_poisoned`；不得放行新请求去清掉旧回调字符串

### S-85e05b8611f0e10a.3b7fea157ba82331 另一个上下文改过文件不算「我读过」

**文件版本表按上下文隔离** · 主规格

- **WHEN** 上下文 `甲` 读文件 X（版本 v1），随后上下文 `乙` 把 X 写成 v2，然后 `甲` 对 X 调用 `edit_file`
- **THEN** `甲` 的这次编辑 SHALL 返回 `code:"stale"`（文件读后已变），SHALL NOT 被放行

### S-2c865a621d266bd0.3513fa3b5acc9823 自己的读仍然有效

**文件版本表按上下文隔离** · 主规格

- **WHEN** 上下文 `甲` 读完文件 X 之后没有别人改过 X，`甲` 再调 `edit_file`
- **THEN** 编辑 SHALL 成功，SHALL NOT 报 `not_observed` 或 `stale`

### S-2efc6b04c6009061.63bf035ed9a601b4 两个上下文各自发请求不排队

**每份上下文一份模型网关** · 主规格

- **WHEN** 上下文 `甲` 与 `乙` 几乎同时各发一个 `send_message`
- **THEN** 两个请求的执行区间 SHALL 重叠（按各自 `request_id` 的起止时间核对），SHALL NOT 出现「乙在甲结束之后才开始」

### S-52f7eacd585d1fd2.3cf69d0e46e3fd96 取消只落到自己那份

**每份上下文一份模型网关** · 主规格

- **WHEN** `甲` 与 `乙` 都在跑请求，对 `甲` 调 `cancel_request(甲的句柄, 甲的 request_id)`
- **THEN** SHALL 只有 `甲` 的请求以 `cancelled` 结束，`乙` 的请求 SHALL 照常完成

### S-52c66d380e24d15c.3aa9747960d40a0e 重复销毁不崩

**销毁上下文要真的释放** · 主规格

- **WHEN** 对同一个句柄连续调用两次 `dispose_context`
- **THEN** 两次调用 SHALL 都不崩，第二次 SHALL 不产生额外副作用

### S-3a9ac5e39ed1e148.c823f76efd808ffd 有在途请求时不提前释放

**销毁上下文要真的释放** · 主规格

- **WHEN** 一个上下文仍有模型请求或长命令在执行时调用 `dispose_context`
- **THEN** 新调用 SHALL 立即被拒绝，旧请求 SHALL 被取消或按自身协议结束，资源 SHALL 只在在途计数归零后释放

### S-d988d757db19e546.46bead63c08c6c2b 销毁后浏览器标签页关掉

**销毁上下文要真的释放** · 主规格

- **WHEN** 一个上下文用浏览器打开了页面，随后对它 `dispose_context`
- **THEN** 属于该上下文的浏览器上下文 SHALL 被关闭，它的页 SHALL 不再存在；别的上下文的页 SHALL 不受影响

### S-ceed79c4002aaf34.b6bf2fcca9a25a84 毒化且无法排空时不假装释放

**销毁上下文要真的释放** · 主规格

- **WHEN** 一个上下文已 `context_poisoned`，底层仍无法证明在途调用归零时调用 `dispose_context`
- **THEN** 返回 SHALL 是 `ok:false` 并说明未能排空，资源 SHALL 保留；SHALL NOT 释放网关、删除 callable 或允许同名重建

### S-abceb82a3db73c10.faa537c146e44779 只差大小写的两个名字不共用目录

**spill 目录跟着上下文走** · 主规格

- **WHEN** 上下文 `Agent-7` 与 `agent-7` 各跑一次 `run_command`
- **THEN** 两份 spill 文件 SHALL 落在两个不同目录里，且两次都读得回来

### S-3f94df7f2ef3d381.357238af4ad0c571 名字里的 `..` 不会跑出根目录

**spill 目录跟着上下文走** · 主规格

- **WHEN** 上下文名字是 `..`
- **THEN** 它的 spill 目录 SHALL 仍在 spill 根目录之内，`read_spill` 能正常读回它的文件

### S-722fd5617c8e9b4f.8bae16d0bb178ae9 销毁上下文时删掉它的目录

**spill 目录跟着上下文走** · 主规格

- **WHEN** 一个上下文产生过 3 次工具输出，随后对它 `dispose_context`
- **THEN** 它的 spill 目录 SHALL 不存在了，别的上下文的 spill 目录 SHALL 不受影响

### S-3005784897ba17a3.15c19b37d15eefce 同一上下文并发分配序号不撞

**spill 目录跟着上下文走** · 主规格

- **WHEN** 两个线程用同一句柄同时执行产生 spill 的 `run_command`
- **THEN** 两次调用 SHALL 得到不同序号与不同文件，两份文件内容 SHALL 分别对应各自命令的完整输出

### S-0ad1b4157a24708f.94e0b2b0605a061b 不能用另一个上下文的句柄读引用

**spill 目录跟着上下文走** · 主规格

- **WHEN** 用乙的句柄读取甲目录下的 spill 引用
- **THEN** 返回 SHALL 是 `ok:false`，且 SHALL NOT 返回甲文件的内容

### S-3b442a9143050cf0.008c106e03255b10 路径里加 `..` 也不能跨到别的上下文

**spill 目录跟着上下文走** · 主规格

- **WHEN** 用乙的句柄读取 `<乙目录>/../<甲目录>/000001-stdout.txt`
- **THEN** 规范化之后 SHALL 被判定在甲目录，返回 `ok:false`，SHALL NOT 用 `fopen` 读到甲文件

### S-f0c6aaef261d6650.ff446d6b02696e91 重启后继续编号，不覆盖旧引用

**spill 目录跟着上下文走** · 主规格

- **WHEN** 某上下文已经写出 `000001-stdout.txt`，进程重启并对同一名字重建上下文，再执行一次会产生 spill 的命令
- **THEN** 新文件 SHALL 使用更大的序号，`000001-stdout.txt` 的旧内容 SHALL 保持不变，旧引用仍读回旧内容

### S-d32b88681f89fd91.57e47ec37c282c59 保留名不能作为上下文

**spill 目录跟着上下文走** · 主规格

- **WHEN** 用 `no-session` 或 `_it_x` 调用 `create_context`
- **THEN** 返回 `reserved_context`，启动清理即使删除这些目录也 SHALL NOT 删掉合法上下文的数据

### S-1da607421b71dd6f.5565ee2ea2314b6e 读取各上下文自己的工作区

**按上下文读取当前工作区** · 主规格

- **WHEN** 上下文甲与乙分别设置为不同工作区，随后分别调用 `get_workspace`
- **THEN** 两次结果分别等于甲与乙的当前工作区，第二次读取不覆盖第一次的业务值

### S-d3655c3c6893df45.47b7f21ad380c710 未知句柄不隐式创建

**按上下文读取当前工作区** · 主规格

- **WHEN** 对从未创建或已经销毁的句柄调用 `get_workspace`
- **THEN** 返回 `ok:false` 和 `unknown_context`，随后用同名 `create_context` 仍得到全新上下文

### S-c69656e5dd94a83c.039f634643244164 查询不改变上下文状态

**按上下文读取当前工作区** · 主规格

- **WHEN** 一个上下文已有工作区、文件读取记录和 spill 序号，调用 `get_workspace` 后继续执行原有操作
- **THEN** 工作区、文件版本记录和后续 spill 序号与未调用查询时一致
