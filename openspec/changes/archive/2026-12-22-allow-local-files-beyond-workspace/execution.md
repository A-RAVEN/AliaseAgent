# 本机文件访问核对

## 改动与边界

工作区作为相对路径默认目录。读、写、编辑、列目录、图片和两种搜索可操作其他本机目录。命令 workdir、工具授权和附件 ID 的可见性各自保持原规则。`write_file` 可以覆盖文件。`edit_file` 要求先读，目标版本变化后拒绝提交。

前审发现成员表关联列、有效工作区、受控图片与跨工作区版本记录四处风险。修正 group_session_id 和移除、历史可见范围检查，默认目录对齐 Config。后审发现图片路径在各入口不一致，改为普通图片按实际路径统一核对，受控图沿用附件 ID。保留既有每工作区写锁和生图锁，在 DLL 的提交锁内记录对应版本，避免跨工作区提交与观察之间插入另一笔写入。

## 操作与结果

- `build/files-cpp-build.log` 与 `build/files-cpp.log`。Release 侧库和 Catch2 通过 111 个用例、379 条断言。覆盖兄弟路径、绝对路径、中文、实际 rg 同名文件搜索和图片。现有平台条件分支未触发的项目包括目录 ACL 拒绝、缺失 rg 及不可解析路径。
- `build/files-rust.log`、`build/files-recheck.log`。Rust 经本机 Release DLL 在各自工作区读取同一文件，先编辑成功、后编辑返回 stale，最终磁盘内容等于首次修改。另核对外部图片、受控图片、可见引用和移除成员。外部桥只验证实际文件字节装配。
- 锁调整后 `build/files-commit-build.log` 和 `build/files-commit.log` 通过写入、取消、观察与提交检查 62 项、212 条断言。`build/notice-recheck.log` 中 files_real_sidecar 复核最终 DLL 通过，同一批的通知历史用例修订见另一个变更记录。不同阶段有重叠，不相加计数。
- 原开发窗口及它加载的 dev-native DLL 保留。没有切换用户实例或使用日常群发起请求，未验证新版实窗、真实模型决策或移动端。没有安装或发布。

独立复审已核对受控图片与最终版本记录修订，无新增阻断。两个上下文共用旧版本后按顺序提交，未用该用例宣称同时提交的所有时序都已覆盖。两个 change 的严格规格检查通过。

## 群成员分发补验

`build/file-grant.log` 首次运行将 read_image 误判为豁免。核对 work.rs 的 READERS 后确认图片操作按任务授权。修订预期为 finished，`build/file-grant-verified.log` 通过。真实模板启用写入，未认领时 execution_permission_required 且目标不存在，群主通过不同步骤发布、认领后实际写入、读取、编辑、读图。对应审计为 finished、exempt、finished、finished。核对落盘内容、实际交付入库及两个成员历史，复用 `build/files-recheck.log` 的消息预览和移除成员用例。独立后审通过。本轮由测试给出工具参数，不涉及模型决策或实窗。

## 2026-12-22 归档核对

3.1、3.2 对应的群内授权与实际磁盘结果见 `build/file-grant-verified.log` 和 `build/files-recheck.log`。同一工作区外目标在无许可时未创建，认领后写入、读取、编辑及交付成功，另核对预览与移除成员的访问边界。[第六批](../2026-12-24-simplify-everyday-agent-interactions/batch-6.md)的真实群「第六批 · 界面布局」还记录了 1171 拒绝及只读成功、1172/1177 分别认领后 1179/1187 实际编辑。两组证据分别证明工作区外实际读写和真实成员按权限操作，未把测试提供的参数当作模型自主跨目录选址。

同步时沿用现行大批量编辑和文件预算，仅合入路径与同文件并发规则。
