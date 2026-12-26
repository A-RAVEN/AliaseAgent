# skills

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-ff42cc9a3e3d4f9f.1620e28e44545eb8 没有技能目录时零打扰

**技能目录的存放与发现** · 主规格

- **WHEN** 用户从未创建 `<主目录>/.aliasagent/skills/`，启动应用
- **THEN** 启动不出现任何技能相关提示或错误，其余功能不受影响

### S-13154729aa4f04a5.650791cbef5a76ea 放入即发现（无需重启）

**技能目录的存放与发现** · 主规格

- **WHEN** 应用在运行中，用户把一个合法技能目录放入 `<主目录>/.aliasagent/skills/`，然后发出下一条消息
- **THEN** 该轮请求的系统提示词目录含这个新技能（名字与描述可见），无需重启应用

### S-02471df48afbe607.82138bcfa975f0c4 未变文件不被重读

**技能目录的存放与发现** · 主规格

- **WHEN** 连续两轮装配之间磁盘上没有任何技能文件变化
- **THEN** 第二轮的增量刷新实际重读文件数为 0（测试可见计数证明），目录内容与第一轮相同

### S-1d351579db5b9ac1.be93353a6f03cd25 一轮内视图一致

**技能目录的存放与发现** · 主规格

- **WHEN** 某轮装配完成后、该轮工具还在执行时，用户改动了某技能的 `SKILL.md`
- **THEN** 该轮剩余部分仍使用装配时的目录快照，改动到下一轮装配才反映

### S-d22299be569cf5e6.a6fadeab43056795 名字超限的技能不生效且可见

**SKILL.md 元数据校验** · 主规格

- **WHEN** 某技能的 `name` 为 65 个字符（超出规范硬限 64）
- **THEN** 该技能不出现在技能目录，且用户能看到一行含该技能名与"name 超过 64 字符"含义明确的失败原因

### S-7e74fa9bfe7a80f0.74ccf0856f751755 未知字段不挡加载

**SKILL.md 元数据校验** · 主规格

- **WHEN** 某技能 frontmatter 除规范六字段外还带 `context: fork`（Claude Code 扩展字段）
- **THEN** 该技能照常生效，`context` 键被忽略

### S-ddb590b15b0747f2.ca27db24c96fd5f9 name 与目录名不一致

**SKILL.md 元数据校验** · 主规格

- **WHEN** 技能目录叫 `pdf-tools` 而 frontmatter `name` 是 `pdf-processing`
- **THEN** 校验失败，该技能不入目录且给出可见的失败原因

### S-33ce8f8b2bc5aae0.847fbaf7b1df2906 没有技能也给出写作简则

**技能目录注入系统提示词** · 主规格

- **WHEN** 生效技能集合为空（用户从未创建技能目录，或目录里没有通过校验的技能）
- **THEN** 该轮请求的系统提示词不含 "Available skills" 标题与清单行，但含创建技能简则，简则写明目录位置、技能名规则、frontmatter 必填字段与「写好下一条消息生效」

### S-b4419a58944222a1.35f52a6cf8f617d2 有技能时清单与简则同在

**技能目录注入系统提示词** · 主规格

- **WHEN** 至少一个技能生效
- **THEN** 该轮请求的系统提示词的技能段同时含生效技能清单与创建技能简则

### S-58b8787222a99900.bfae35d501a033eb 加载正文

**load_skill 无条件交付工具** · 主规格

- **WHEN** 模型调用 `load_skill` 且 `skill` 指向一个合法已生效技能、不带 `file`
- **THEN** 返回该技能 `SKILL.md` 中 frontmatter 之后的正文（frontmatter 不在返回内容里），短正文时 SHALL 为全文内联

### S-bcbdbc8bb008d8f3.f578a7dfb56372db 加载附属文件

**load_skill 无条件交付工具** · 主规格

- **WHEN** 模型调用 `load_skill` 带 `file: "references/REFERENCE.md"`
- **THEN** 返回该文件全文（附属文件 SHALL NOT 被切除任何 frontmatter 段落）

### S-205f8ceb8a018b8e.4fdc7ae44b02e20a 未生效的技能名报错可见

**load_skill 无条件交付工具** · 主规格

- **WHEN** 模型调用 `load_skill` 传入磁盘上不存在的技能名
- **THEN** 返回 `ok:false`，错误文本 SHALL 含该技能名与原因，SHALL NOT 静默返回空内容

### S-e5bc8326d3b7185f.df829dbfeeea96a9 校验失败的技能加载被挡

**load_skill 无条件交付工具** · 主规格

- **WHEN** 磁盘上存在目录 `broken-skill/` 且其 `SKILL.md` 校验失败（如 `name` 超长），模型调用 `load_skill(skill: "broken-skill")`
- **THEN** 旧核心 生效集合拦截，返回 `ok:false` 且原因指明"校验失败"（可引用启动时的失败提示），该技能正文 SHALL NOT 进入模型上下文

### S-dcada389fe6d2876.db7dc16a6ce2020d 穿越路径被拒

**技能路径的双侧防护** · 主规格

- **WHEN** 模型调用 `load_skill` 带 `file: "../../config.json"`
- **THEN** 返回 `ok:false` 且错误说明路径超出技能目录，`~/.aliasagent/config.json` 的内容 SHALL NOT 出现在结果中

### S-3e27684b801a5a75.b951df4b331e85c8 非法字符的技能名不触文件系统

**技能路径的双侧防护** · 主规格

- **WHEN** `skill` 传入 `../evil` 或含大写字母的名字
- **THEN** 返回 `ok:false`，校验在字符集关卡即拒

### S-04d8f58557e14be2.c6e0c0c2fa3a4105 两侧切除行为互验

**技能路径的双侧防护** · 主规格

- **WHEN** 对同一份边角夹具（正文中含独立 `---` 行的技能）分别跑 旧核心 校验侧与 C++ 加载侧测试
- **THEN** 两侧认定的 frontmatter 边界 SHALL 一致（C++ 返回正文 SHALL 等于 业务进程侧解析后的同一区间）

### S-b189f69e48b6a08d.8683e077673e5b46 子 agent 继承目录

**技能对子 agent 自动可用** · 主规格

- **WHEN** 主会话模板含 `load_skill` 且有生效技能，主会话 spawn 一个子 agent
- **THEN** 子 agent 的首轮系统提示词含同样的技能目录段
