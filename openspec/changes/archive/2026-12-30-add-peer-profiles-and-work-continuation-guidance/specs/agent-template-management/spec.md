## ADDED Requirements

### Requirement: 模板与成员支持可选同伴协作备注（`peerNotes`）及只读草稿生成

系统 SHALL 为模板配置增加可选纯文本字段 `peer_notes`（API/CLI 字段名 `peerNotes`），用于描述该模板在多人群协作中的行为特点与配合建议。该字段在 `template.save`、`template.patch` 与 `template.derive` 中 SHALL 遵循四态语义：
- 省略或显式 `null`：修改既有模板（`template.save` 编辑或 `template.patch`）时保持原值；**新建模板或通过 `template.derive` 派生模板时默认留空，MUST NOT 继承 `general` 或源模板的 `peer_notes`**；
- 空字符串或纯空白：清除并移除 `peer_notes` 键；
- 非空字符串：去除首尾空白后校验 Unicode 字符数不超过 1000 且不含除换行符（`\n`）与制表符（`\t`）以外的控制字符，校验通过后存储；
- 非字符串类型（数字、布尔、数组、对象）：以 `-32602` 拒绝并点名 `peerNotes` 字段。

`config.json` 加载归一化 SHALL 对 `peer_notes` 执行等价的类型校验与空白归一化。`templates::caller_summary` 与 `templates::effective` MUST NOT 透出 `peer_notes`。

群成员覆盖层 SHALL 支持可选字段 `overrides.peerNotes`（遵循相同的字符数上限与控制字符校验）；传入空字符串或纯空白时清除覆盖（不保留空键）并回退模板 `peer_notes`，非空字符串在当前群内覆盖模板值。`template.list` 与 `config.get` SHALL 透出非空的 `peer_notes`，`template.list` 另透出 `fields.peerNotes` 说明。

系统 SHALL 提供只读方法 `template.peerNotes.draft`（同时纳入 `methods.json` 路由契约与移动端白名单），仅基于本地 SQLite 既有持久化记录（`group_members`、`group_task_evidence(kind='steps')`、`gateway_attempts` 与 `group_activities(control=0)` 中指定模板及可选 `groupId`/`memberId` 的近期有界样本）返回结构化统计与简短可编辑中文草稿。该方法 MUST 严格只读（提前返回，绝不写入 `config.json`、广播 `config.changed` 或写入数据库），无历史样本时 SHALL 返回空草稿与明确提示；正式备注 MUST 仅在用户确认后经正常保存入口写入，任何 Agent MUST NOT 静默自动写入或覆盖同伴协作备注。

#### Scenario: 新建与派生模板默认不继承 `peerNotes`，清空与越界被正确处理

- **WHEN** `general` 模板配置了非空 `peer_notes`，用户新建模板「甲」或从 `general` 派生模板「乙」且均省略 `peerNotes`；随后用户尝试向模板「甲」保存超过 1000 字符或非字符串类型的 `peerNotes`
- **THEN** 模板「甲」与「乙」创建后均不带 `peer_notes`；超长或非字符串请求被 `-32602` 拒绝并点名 `peerNotes` 且不改动配置；传入空串 `""` 时移除已有的 `peer_notes`

#### Scenario: 群成员 `overrides.peerNotes` 覆盖模板值且留空回退

- **WHEN** 模板配置了 `peer_notes = "模板备注"`，用户通过 `group.member.update` 为该群成员设置 `overrides.peerNotes = "群内覆盖备注"`，随后再以空串清空覆盖
- **THEN** 覆盖生效期间该成员在当前群的生效同伴备注为 `"群内覆盖备注"`；清空覆盖后 `overrides` 不残留空 `peerNotes` 键并回退为 `"模板备注"`，原模板配置不受影响

#### Scenario: `template.peerNotes.draft` 只读返回统计草稿且不落盘

- **WHEN** 用户对已有真实群协作历史的模板调用 `template.peerNotes.draft`，以及对零历史的新模板调用 `template.peerNotes.draft`
- **THEN** 前者基于真实落库记录返回非空统计（`sampleSteps > 0`、`stats`）与一段可编辑中文草稿，后者返回 `sampleSteps = 0`、`draft = ""` 与明确提示；两次调用前后 `config.json` 字节与数据库均无任何写入变更
