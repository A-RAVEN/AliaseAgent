## ADDED Requirements

### Requirement: 通用设置面承载全局命令 grace

系统 SHALL 提供一个**独立通用设置面**承载全局命令 grace 旋钮（`command.grace_ms`，用户可编辑、带缺省与范围提示）。该面 SHALL NOT 是「全局设置菜单（左栏底部唯一管理入口）」那条要求的两项菜单——**那条「恰好两项」用户明令保持不变**，grace 旋钮 MUST NOT 作为第三项塞进该菜单。通用设置面 SHALL 复用现有管理页/`App.panel` 机制，MUST NOT 新写第二条管理路由。桌面模板管理页提供独立全局设置区，另 SHALL 支持 config.json 编辑全局 grace 并在用户文档写明。

#### Scenario: grace 旋钮不在两项菜单里
- **WHEN** 用户打开左栏底部「设置」菜单
- **THEN** 菜单仍恰好两项（Provider 配置 / 模板配置），grace 旋钮 SHALL NOT 出现在该菜单

#### Scenario: 通用设置面可改 grace
- **WHEN** 用户在通用设置面修改全局 grace 并保存
- **THEN** `command.grace_ms` SHALL 更新，后续 `run_command` SHALL 用新 grace（无需重启）

#### Scenario: config 编辑兜底
- **WHEN** v1 尚无 UI 旋钮，用户直接编辑 config.json 的 `command.grace_ms`
- **THEN** 核心 SHALL 读入新值生效，用户文档 SHALL 写明该键与缺省/范围
