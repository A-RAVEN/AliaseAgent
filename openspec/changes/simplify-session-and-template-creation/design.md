## Context

SessionList 已有默认单聊、空群、配置三个回调，使用定高虚拟列表。App 在主区域挂载 ConfiguredCreation，组件内持有会话类型、模板及实例说明。TemplatesPage 已处理工具、头像、场景组合和模板保存，当前将列表及表单放在同一管理界面。两端共用 Web 代码。

| 现有验收编号 | 可复核的截图与读数 |
| --- | --- |
| L03、S01、S07–S09 | [Android 列表](../add-android-mobile-client/evidence/mouse/android-single-back.png) 三个创建入口与每行改名、删除同屏。[Windows 默认单聊](../add-android-mobile-client/evidence/mouse/win-new-single.png) 和 [Android 删除确认](../add-android-mobile-client/evidence/mouse/android-delete-confirm.png) 用于回归。 |
| S02–S05、G01–G02 | [三段说明读回](../add-android-mobile-client/evidence/mouse/android-configured-readback.png)、[Windows 空群](../add-android-mobile-client/evidence/mouse/win-created-empty-group.png) 给出成功态。配置取消、创建错误和配置群公告仍需补验。 |
| T01–T05、T13–T15、L09–L10 | [已修复布局的模板页](../add-android-mobile-client/evidence/mouse/android-template-layout-fixed.png) 已排成单列，但同一模型仍有两个入口。[返回列表](../add-android-mobile-client/evidence/mouse/android-template-back-fixed.png) 是已有能力。聊天键盘修复不能作为模板长表单可保存的证据。 |

## Goals / Non-Goals

覆盖新建会话、列表行操作、独立模板编辑及从配置单聊中临时新增模板。聊天时间线、配对、群成员编辑、旧 Flutter 模板管理器、模型发现与模板持久化协议沿用各自原有范围。

## Decisions

1. **复用响应式布局断点。** 宽屏主按钮和下拉共用创建回调；窄屏使用一个带文字的新建菜单，类型选项无需猜图标。按布局宽度判断可适配 Windows 窄窗和 Android 横屏。菜单项体现可用性，忙碌时防止连续提交；整行导航和「更多」为相邻可聚焦控件。菜单以记录 ID 锚定，避免虚拟行复用后作用到另一条记录。
2. **模板列表与表单各占一个视图。** 设置管理从列表进入编辑；配置单聊仅进入新增表单。App 保留调用来源及父草稿，子表单独立持有模板字段。取消恢复原选择和预览；保存刷新模板清单并选中新名称，保留原说明及可沿用的显式组合；对于与新模板不兼容的组合在提交前显示差异并允许调整。模板保存与会话提交分两步，保存已成功但重读失败时只重读，避免重复写入。
3. **统一模型选择的提交事件。** 下拉列表支持按显示名或 ID 过滤，明确选择目录条目才调用现有回填逻辑，手输模式显式确认 ID，搜索过程只更新过滤词。区分 HTTP、已登记 Codex、本地 Codex 的必填、档位来源、窗口与模态处理，保留未触碰字段及手选空工具列表。目录异步返回须核对当前 provider，防止旧结果覆盖新输入。
4. **键盘与返回共享一套表单状态。** 手机内容区独立滚动，底部操作区跟随实际可视高度并给末项留足空间。返回先退出最上层选择器或编辑器，错误展开所属分组并定位字段。桌面以 Escape 返回相应上一层，焦点回到发起控件。

## Risks / Trade-offs

- 单一手机入口让默认单聊多点一次。将普通单聊排在首位，同时用 Windows 主按钮保留高频快捷路径。
- 新模板可持久复用。取消父会话时保留已保存模板；在子表单按钮使用「保存模板」说明写入对象。
- 旧自动化可能直接点原常驻按钮。更新用例从「更多」或新建菜单进入，并保留底层 RPC 类型、目标和次数断言。

## Migration Plan

随共享前端资源更新桌面及 Android 壳。实施时运行组件与双端 GUI 回归；回退前端资源即可恢复旧布局，同一核心继续读取已保存模板和会话。
