## MODIFIED Requirements

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

### Requirement: run_command 的结果头尾都留，且引用可读

`run_command` SHALL 按 `tool-output-spill` 的契约交付结果：stdout 与 stderr 的完整输出各先落盘（`<上下文句柄的无损编码>/<6 位序号>-<流>.txt`），超限时内联头尾各 `preview_chars` 个字符（缺省 1000）并给出引用。`read_spill` SHALL 只允许读取本上下文目录内的引用，并 SHALL 有一条用例证明用另一个上下文的句柄读取会被拒绝。

SHALL NOT 再保留"只截到尾部 + 系统临时文件路径"的旧行为。

宿主 SHALL 按实际容量投递或提供授权续读，保留两条流的引用、省略量和退出信息。

#### Scenario: 构建失败的头一条错误可见
- **WHEN** 执行一条先打印 500 行日志、再在头部第 2 行打出 `error C2065` 的命令
- **THEN** 结果里 SHALL 能看到那条 `error C2065`（因为它落在头部 1000 字符内），且 SHALL 给出 spill 引用

#### Scenario: 尾部也在
- **WHEN** 同一条命令的最后一行是 `Build FAILED.`
- **THEN** 结果里 SHALL 也能看到 `Build FAILED.`（落在尾部 1000 字符内）

#### Scenario: 长结果分页时引用仍可见
- **WHEN** 单流预览长度设为 4000，拼好的正文超过 8000 字符
- **THEN** 结果尾部 SHALL 仍含 spill 引用与省略量，且 `read_spill` 能按该引用读回文件里的任意合法区间；引用之后是否还有超时/退出码行不影响判定

#### Scenario: 超时或非零退出码之后引用仍在尾部
- **WHEN** 一条命令超时或退出码非零，结果里因此追加了 `[timed out …]` 或 `[exit code: …]`
- **THEN** spill 引用与省略量 SHALL 仍位于尾部可见区域，SHALL NOT 因为「不再最后一行」丢失

#### Scenario: 两条流同时超限时各给一个引用
- **WHEN** 一条命令的 stdout 与 stderr 都远超预览阈值
- **THEN** 两条流的截断字段 SHALL 都为真，且 SHALL 各给一个引用；两个引用 SHALL 指向**不同**文件，两个文件 SHALL 各自等于该条流的完整输出字节数

#### Scenario: 另一个上下文不能读这份引用
- **WHEN** 甲产生一份 spill 文件后，用乙的句柄调用 `read_spill` 读取甲返回的绝对路径引用
- **THEN** 结果 SHALL 是 `ok:false`，且错误 SHALL 指出引用不属于乙的上下文，SHALL NOT 返回甲文件内容
