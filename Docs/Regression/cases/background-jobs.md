# background-jobs

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-f67701aa5ee85a81.6b36e14f9e55bd2d job 归上下文且 dispose 终止

**后台 job 登记处与生命周期** · 主规格

- **WHEN** 上下文甲有一个在跑后台 job，`dispose_context(甲)`
- **THEN** 甲的 job 进程树 SHALL 被终止、登记处清空；上下文乙的 job SHALL 不受影响

### S-3b683857e893f497.63255354215d0644 子进程不孤儿

**后台 job 登记处与生命周期** · 主规格

- **WHEN** 后台 job 再起子进程，随后 job 被 kill 或上下文销毁
- **THEN** 子进程 SHALL 一并终止（按进程标识核对不残留），即便宿主已在 job 内（`in_job=false` 路径）

### S-0dc89ae589968504.3e349e1c41bdb0fa 后台 job 不被 grace 杀

**后台 job 登记处与生命周期** · 主规格

- **WHEN** 一个后台 job 跑得远超 grace
- **THEN** 它 SHALL 继续运行直到自然结束或被显式终止，不因 grace 到点被杀

### S-dc6288a4c470d335.2a87c498951e4f93 增量读运行中 job

**job 工具（job_output / job_kill / job_list）** · 主规格

- **WHEN** 对一个运行中 job 连续两次 `job_output`
- **THEN** 第二次 SHALL 只返回自第一次以来的新增输出，不重复已读部分

### S-a38717dde7a6bd86.0c83067cdb8af890 读已结束 job 拿结果

**job 工具（job_output / job_kill / job_list）** · 主规格

- **WHEN** job 已结束后 `job_output`
- **THEN** SHALL 返回 exit_code / status（done/failed/killed）与输出 spill 引用

### S-5d1742e2472dfd73.813d164540e71409 wait 超时不杀 job

**job 工具（job_output / job_kill / job_list）** · 主规格

- **WHEN** `job_output(wait=true, timeout_ms=短)` 而 job 仍在跑
- **THEN** SHALL 在等待超时附近返回（job 仍在跑），job SHALL NOT 被终止

### S-bd63913d84d17eae.e4ff2e7887e9f72d 未知 job_id 可归因

**job 工具（job_output / job_kill / job_list）** · 主规格

- **WHEN** `job_output` / `job_kill` 给一个不存在的 job_id
- **THEN** SHALL 返回可归因错误，MUST NOT 静默成功

### S-070da23797c8ce6c.a8822015e3e8ee0f 完成通知署名区别于正文

**job 完成通知（署名与内容）** · 主规格

- **WHEN** 一个后台 job 结束
- **THEN** 产生的通知 SHALL 标记为运行时通知（job-settled），含 job_id / exit_code / status / 输出引用，且不冒充 agent 正文

### S-9cbf411d66fba9a4.9afb3b65048c8472 失败与被杀也通知

**job 完成通知（署名与内容）** · 主规格

- **WHEN** job 以 failed 或被 job_kill 终止
- **THEN** SHALL 同样产生完成通知，status 分别为 failed / killed，不静默
