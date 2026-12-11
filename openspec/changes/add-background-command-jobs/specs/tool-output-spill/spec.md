## ADDED Requirements

### Requirement: 运行中的 spill 文件可增量读回

后台 job 的输出 SHALL 在运行中持续流式写入其 spill 文件（不只跑完才写）。`read_spill` SHALL 能读一个**仍在增长**的 spill 文件：返回当前已写入的字节范围，MUST NOT 要求文件已写完。读取运行中文件 SHALL 与读取已完成文件走同一套字节范围/编码校验（不截断多字节字符、只认 spill 目录）。job 结束后该文件 SHALL 是完整输出。

#### Scenario: 运行中可读已写部分
- **WHEN** 一个后台 job 正在产出输出，`read_spill` 读其 spill 文件
- **THEN** SHALL 返回当前已写入的字节，不报错、不要求 job 结束

#### Scenario: 结束后是完整输出
- **WHEN** job 结束后再读同一 spill 文件全文
- **THEN** SHALL 等于该 job 的完整输出字节（与同步落盘同一套写入规则）