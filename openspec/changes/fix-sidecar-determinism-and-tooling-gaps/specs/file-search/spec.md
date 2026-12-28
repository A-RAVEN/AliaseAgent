## ADDED Requirements

### Requirement: `grep_file` 多文件匹配结果按路径确定性排序

`grep_file` 在调用 `rg --json` 检索工作区时 SHALL 传入 `--sort path`，确保对相同工作区与相同查询的多次调用始终按路径升序返回稳定一致的文件与匹配顺序，不再受多线程遍历竞态影响。

#### Scenario: 多文件命中按路径升序稳定返回

- **WHEN** 在包含多个匹配文件的工作区中重复调用 `grep_file`
- **THEN** 返回的匹配条目 SHALL 按相对路径升序排列，且多次调用的文件与行顺序完全一致
