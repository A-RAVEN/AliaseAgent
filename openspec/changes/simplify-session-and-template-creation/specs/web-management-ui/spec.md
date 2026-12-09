## MODIFIED Requirements

### Requirement: 会话管理 RPC 与侧栏交互
核心 SHALL 提供 `session.create/delete/rename/switchTemplate`，复用 SessionRepository 与 AgentSessionController（组合根须构造其实例并注入回调）。delete SHALL 复刻 Flutter 删除序列（cancel→disposeAndRemove→sessionRepo.delete，含「底层未证明排空不许假装删成功」的失败放弃分支）+ beginDelete/endDelete 守卫；rename/delete SHALL 自查存在性，不存在返回可归因错误（不静默 no-op）。web 侧栏 SHALL 支持新建/删除（确认）/重命名（内联）；侧栏（含页脚）MUST NOT 提供模板选择器或群聊模板说明条——模板切换入口归单聊输入区（见 `web-chat-screen` 的「单聊输入区模板选择器与切换失败提示」），切换失败 SHALL 在**输入区**显示阶段与候选名。

#### Scenario: 新建会话
- **WHEN** 用户在宽屏点击主按钮「新建单聊」，或在窄屏「新建」菜单选择普通单聊
- **THEN** session.create 创建并选中，可立即发消息

#### Scenario: 删除会话需确认且守卫生效
- **WHEN** 用户点删除并确认
- **THEN** 先弹确认；删除走 beginDelete 守卫（删除进行中拒绝切换、等待在途切换），清理上下文，侧栏移除；底层未证明排空时不假装删成功

#### Scenario: 删除进行中切换被拒
- **WHEN** session.delete 进行中调用 session.switchTemplate
- **THEN** 返回 deleting 阶段可归因拒绝，删除不得先于在途切换返回

#### Scenario: 重命名/删除不存在会话可归因
- **WHEN** 对不存在的 sessionId 调 rename/delete
- **THEN** 返回可归因错误，不静默 no-op

#### Scenario: 切换模板失败可归因
- **WHEN** 用户从单聊输入区切换到预检失败的模板
- **THEN** 输入区显示失败阶段与候选名，旧实例与数据库不变，不静默退回 general

#### Scenario: 侧栏页脚只剩设置与用户头像
- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚里只有全局设置菜单与用户头像块，没有模板选择器、没有群聊模板说明条；模板切换只能从单聊输入区发起

### Requirement: 全局设置菜单（左栏底部唯一管理入口）

web 客户端 SHALL 在**常驻左栏的底部**（用户头像块之上、同一 footer 区）提供全局设置按钮（图标 + 「设置」文字），单聊、群聊与无选中会话三种状态下 SHALL 都可见且可用；管理入口 MUST NOT 依赖主区类型。点击按钮 SHALL 在其**上方**浮出一张圆角菜单（浮层，不挤动会话列表），每项 SHALL 由**图标 + 文字**组成。

菜单 SHALL **恰好两项**：「Provider 配置」打开既有 `ProvidersPage` 覆盖层；「模板配置」打开既有 `TemplatesPage` 覆盖层。MUST NOT 出现第三项，MUST NOT 加入用户资料 / 关于 / 反馈 / 登录等任何其它入口（用户 2026-11-25 明令「我说了要哪些就是哪些」）。两项 SHALL 复用现有管理页与 `App` 的 `panel` 状态（`setPanel('providers' | 'templates')`），MUST NOT 新写管理屏或第二条管理路由；管理页 SHALL 只覆盖主区，左栏保持可见可点（沿用「会话列表常驻左侧与主区切换」）。点菜单项后菜单 SHALL 关闭并打开对应管理页；菜单打开时点菜单外或按 `Escape` SHALL 关闭菜单并把焦点还给按钮；菜单已打开时再次点按钮 SHALL 关闭菜单。

按钮 SHALL 是真实 `button`，带 `aria-haspopup="menu"` 与反映开合态的 `aria-expanded`；菜单 SHALL 带 `role="menu"`，两项 SHALL 是 `role="menuitem"` 的可聚焦控件。全局管理入口 SHALL 全页唯一。按配置创建单聊时，只允许从模板选择处新增一份模板并回到原草稿；此上下文动作不得打开模板管理列表、编辑其他模板或进入 Provider 管理（旧入口的撤除见 `web-chat-screen` 的「单聊头部不承载管理入口」）。

#### Scenario: 群聊下打开模板配置

- **WHEN** 当前会话是群聊，用户点左栏底部的「设置」再点「模板配置」
- **THEN** `TemplatesPage` 覆盖层打开且只盖住主区，左栏仍可见、仍可点；菜单已关闭；群视图不因打开管理页而卸载或重置

#### Scenario: 单聊下打开 Provider 配置

- **WHEN** 当前会话是单聊，用户点左栏底部的「设置」再点「Provider 配置」
- **THEN** `ProvidersPage` 覆盖层打开；关闭后回到打开前的会话，标题与消息不变

#### Scenario: 菜单恰好两项且没有别的入口

- **WHEN** 用户点开全局设置菜单
- **THEN** 菜单项恰好 2 项，文字逐字为「Provider 配置」「模板配置」，每项带图标；菜单里没有用户资料 / 关于 / 反馈 / 登录或任何第三项

#### Scenario: 没有选中会话时入口仍在

- **WHEN** 用户删掉最后一条会话、主区是空聊天屏
- **THEN** 左栏底部「设置」按钮仍可见可用，点开仍是两项；打开 / 关闭管理页不报错

#### Scenario: 菜单开合与键盘

- **WHEN** 菜单打开时按 `Escape`，或点菜单外区域；或用户连续点两次设置按钮
- **THEN** 菜单关闭（`Escape` 后焦点回到设置按钮；第二次点按钮也是关闭），页面不留下不可关闭的浮层

#### Scenario: 单聊与群聊切换入口不消失

- **WHEN** 用户在单聊与群聊之间来回点选
- **THEN** 设置按钮始终在左栏底部（用户头像块上方）、位置与可用性不变，两个菜单项仍都能打开对应管理页

### Requirement: 模板编辑器的 provider 驱动模型与档位

web 模板页 SHALL 保留既有 provider 下拉（列出全部 provider，含 Codex 型）；选中 Codex provider 时：使用一个可搜索的模型选择器，数据来自该 provider 的 `models`（为空时先触发一次 `provider.probe`，显示 loading/失败态）；思考强度改为下拉，选项来自所选模型的 `supportedReasoningEfforts`，缺省预选 `defaultReasoningEffort`；**工具子集勾选保留**（与内置同语义，决定 MCP 桥上暴露哪些应用工具——2026-12-05 用户裁定）；隐藏 `input_modalities`、上下文窗口、压缩阈值与等待阈值控件（这些对 Codex provider 不适用）；保留系统提示词（人格）与头像控件。选中 HTTP provider 时，同一模型控件 SHALL 支持搜索目录或确认手填模型 ID，复用既有字段、目录回填、校验与保存规则。

`template.save` MUST NOT 再带模板级 `kind` 字段；模板的 `provider` 仍必填（Codex provider 也必须由模板显式引用）。探测与缓存都失败时，编辑器 SHALL 退回模型**自由文本**并显示可见提示（MUST NOT 静默给空下拉或偷偷写一个模型）；保存成功后重开编辑器仍能显示所选 provider/模型/档位。MUST NOT 再存在「种类」下拉。

#### Scenario: 选中 Codex provider 显示模型/档位下拉

- **WHEN** 用户在模板编辑器选中一个已有 `models` 的 Codex provider
- **THEN** 模型选择器列出该 provider 的模型；选中一个模型后 effort 下拉列出其档位并预选 `defaultReasoningEffort`；工具子集勾选照常显示，模态/窗口/压缩控件隐藏

#### Scenario: 目录为空时先探测

- **WHEN** 用户选中一个 `models` 为空的 Codex provider
- **THEN** 编辑器先触发一次 `provider.probe`（有 loading 态）；成功则填充模型下拉，失败则模型自由文本 + 可见提示

#### Scenario: 探测与缓存都失败的自由文本降级

- **WHEN** Codex provider 的模型发现两路都失败，且没有旧目录
- **THEN** 模型输入变成自由文本并显示「无法获取 Codex 模型目录」的可读提示；保存仍可用（当用户填了模型），MUST NOT 静默保存一个空模型

#### Scenario: 模板保存不带 kind

- **WHEN** 用户保存任意模板
- **THEN** `template.save` 的 payload 不含模板级 `kind`；仍带 `provider`；Codex provider 下不因缺 `api_key`/`base_url` 被拒

#### Scenario: HTTP provider 的字段与保存兼容

- **WHEN** 用户在模板编辑器选中一个 HTTP provider
- **THEN** 字段、目录回填、校验与保存 payload 与本能力引入前一致；没有「种类」下拉

## ADDED Requirements

### Requirement: 按屏宽创建与操作会话

宽屏列表 SHALL 提供一步创建普通单聊的主按钮，相邻菜单提供空群及按配置创建。窄屏列表 SHALL 只显示一个「新建」按钮，打开后明确列出普通单聊、空群和按配置创建。配置表单 SHALL 继续支持单聊和群聊。菜单和取消操作 MUST NOT 创建记录。

#### Scenario: 快捷创建与配置创建
- **WHEN** 用户点宽屏主按钮，或在手机新建菜单选普通单聊
- **THEN** 仅创建一个默认单聊并选中，输入区可用；改选空群则创建一个空群并显示首位成员入口。

#### Scenario: 打开、取消或提交配置群
- **WHEN** 用户选择按配置创建，切换到群聊，填写公告并取消或提交
- **THEN** 取消后列表不增加；提交后仅出现一个群，详情读回公告。

#### Scenario: 行操作与选中会话独立
- **WHEN** 用户点会话行的名称或空白，或点同一行的「更多」
- **THEN** 前两者打开目标会话；更多只打开该行菜单，可进入原内联改名或带对象名称的删除确认。点关闭或返回保持当前选中，取消改名保留原名，取消删除保留记录。确认删除按会话类型走既有删除流程。

### Requirement: 从创建草稿新增模板并返回

客户端 SHALL 从设置的模板列表进入独立的新增、编辑或派生表单；配置单聊的模板选择处 SHALL 允许调用同一新增表单。该表单 SHALL 按来源恢复上一层；仅用户最终确认创建会话时才提交会话。

#### Scenario: 携带配置草稿创建模板
- **WHEN** 用户已填写共用、专属和实例追加说明，进入新增模板并保存
- **THEN** 原表单恢复原会话类型和三段说明，模板列表包含并选中新模板，预览按新模板生成；此时列表内尚无新会话。提交后保存的实例使用新模板及原说明。

#### Scenario: 取消、返回和失败
- **WHEN** 用户打开子表单后取消或用系统返回退出，或在子表单提交重名模板
- **THEN** 取消或退出恢复此前选择、组合及说明；重名错误留在原编辑器且可就地修正。模板已保存但会话创建失败时仍保留所选模板和草稿，再提交仅重试会话创建。

### Requirement: 模板分组编辑和手机保存

模板表单 SHALL 展示「基础」的模板名、执行方式与适用的模型选择；「角色」包含提示词、头像和场景组合；「工具」包含既有应用工具授权与适用的生图覆盖；「高级」承载适用的运行参数并可折叠。已有配置、派生、缺失工具、模板生效时机与头像省略语义 SHALL 沿用既有约定。窄屏编辑时 SHALL 提供位于软键盘和系统导航安全区上方的保存与取消操作，使最后一项可滚入可见区。

#### Scenario: 同一控件按名称搜索和手填
- **WHEN** 用户输入目录显示名或 ID，选中任一 HTTP 目录条目，随后重开修改为自定义模型 ID
- **THEN** 目录选择保存完整 ID，展示目录带入的窗口、模态与可用推理档位；手工确认保存原样输入的有效 ID。仅搜索或目录刷新不会更改已保存模型。

#### Scenario: 使用本地 Codex 或已登记的 Codex
- **WHEN** 用户创建本地 Codex 模板并将模型留空，或编辑已登记 Codex 模板并从目录选模或在目录不可用时手输
- **THEN** 本地目标沿用其运行时默认模型；已登记目标保留原探测、缓存降级和档位规则。两者均保留具体桥接工具授权，跳过 HTTP 专有字段校验。

#### Scenario: 展开高级填写后在手机提交
- **WHEN** 用户在键盘展开时修改底部字段，遇到表单校验失败并修正
- **THEN** 保存控件及当前输入可见，错误关联到相应分组和字段，失败后草稿仍可编辑；保存成功后回到调用方，重开可读回修改和原有未编辑值。
