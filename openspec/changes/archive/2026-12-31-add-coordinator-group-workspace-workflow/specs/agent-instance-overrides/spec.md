## ADDED Requirements

### Requirement: 成员级写路径白名单（`writablePaths`）与执行期物理硬拦截

成员覆盖层 `overrides_json`（经 `templates::overrides()` 统一解析保存，与既有工具子集、提示词追加、思考强度、同伴备注并存）SHALL 支持可选收紧字段 `writablePaths: string[] | null`，沿用既有三态语义：字段缺席或 `null` 表示不施加额外写路径限制；显式 `[]` 表示合法的零可写路径；非空字符串数组表示仅允许 `write_file` 与 `edit_file` 写入匹配工作区内相对路径模式的路径（如 `openspec/**`、`Docs/**`、`docs/**`、`*.md`）。保存时 MUST 拒绝绝对路径、包含 `..` 路径穿越段或非法模式的条目；编辑成员其他覆盖字段（含 Web `GroupView.tsx` `saveOverrides()` 整份保存）时 MUST 保留既有 `writablePaths` 不丢失，且 `participant create`（`independent.rs`）应用预设时 MUST 同步保留预设默认 `writablePaths`；编辑后通过既有重建实例语义生效。执行期在 Rust 统一工具调用入口（同时覆盖内置网关成员与外部 Codex/ACP 工具桥）落盘前 MUST 对目标路径或最近已存在祖先目录进行 `canonicalize` 物理路径校验，拦截任何不在白名单内、路径穿越或通过符号链接/Junction 逃逸出工作区与白名单的写入，返回可归因错误且不修改磁盘任何字节。

#### Scenario: 写路径白名单放行合法工件目录、跨编辑保留并硬拦截业务源码与路径逃逸

- **WHEN** 群成员覆盖层设置 `writablePaths: ["openspec/**", "Docs/**", "docs/**", "*.md"]` 后，先在 Web 编辑该成员的同伴备注并保存，再分别调用 `write_file` / `edit_file` 尝试写入：① `openspec/changes/demo/proposal.md`；② `src/main.rs`；③ `openspec/../../src/main.rs`；④ 指向工作区外或 `src/` 的符号链接路径；另测显式 `writablePaths: []` 尝试写入 `README.md`
- **THEN** 修改其他字段保存后 `writablePaths` 原样保留；① 成功写入；②③④ 与显式空列表均在落盘前被 Rust 工具层硬拦截并返回 `writable_paths_denied` 错误，对应目标文件零修改；保存包含绝对路径或 `..` 的 `writablePaths` 规则时被保存接口直接拒绝。
