## Context

本 change 合并两条已攒批的小改动（`TODO.md` 的「输入区/侧栏小 UI 精修」与「程序图标」），不新增业务能力，只改 web 客户端的输入区/侧栏观感与产品的程序图标。当前状态（读码确认）：

- **web 模板入口**：`web/src/components/SessionList.tsx` 的页脚渲染 `template-select`（`h-7` 小下拉）与群聊说明 `group-template-note`；切换失败提示 `switch-failure` 也在页脚。`web/src/group/GroupView.tsx` 的发送区把 `speaker-select`（label「发言人」+ `h-7` 小下拉）与文本输入、发送按钮放在同一行 —— 两个「给这条消息选 agent」的控件位置与手感不一致。
- **数据接线**：`App.tsx` 持有 `templates` / `currentAgentType` / `switchTemplate()` / `switchFailure`，经 `ChatScreen`（目前不接收这些 props）与 `SessionList` 两条链传递；`ChatScreen` 内部渲染 `Composer`（`web/src/components/Composer.tsx`，目前只收 `disabled` / `onSend`）。`App.switchTemplate()` 已带群聊守卫并解析「阶段 + 候选名」（`web/src/manage/logic.ts` 的 `formatSwitchFailure`）。
- **测试挂架**：`web/test/harness/main.tsx` 自己复制了 App 的接线（`SessionList` 收模板 props、`ChatScreen` 不收），puppeteer 的 `web/e2e/layout.mjs` / `group.mjs` 断言 `template-select` 在侧栏、群聊时 disabled + `group-template-note`。
- **图标**：`web/src/avatars/identicon.ts` 已有产品 identicon 纯逻辑（FNV-1a 32 → `(hash >>> index) & 1` 取 15 格 → 左右镜像 5×5 → `(hash >>> 0) % 3` 取 `avatarTints`）；`web/src/tokens.ts` 有 `palette.bg = #0b0f19`、`avatarTints[0] = #38BDF8`、`radii.panel = 12`、`spacingScale = [4,8,12,16,24,32,48,64]`。壳 `shell/AliasAgent.Desktop/ShellApplication.cs` 的托盘写死 `SystemIcons.Application`，`MainForm` 未设置 `Icon`，csproj 无 `ApplicationIcon`；Flutter 的 `windows/runner/resources/app_icon.ico` 是 Flutter 默认 logo（`Runner.rc` 的 `IDI_APP_ICON` 引用它）；`web/index.html` 无 favicon。
- **约束**：不新增依赖；不引外部美术资源；禁裸 hex / 任意间距；图标可由产品自己的算法复算。`TODO.md` / `Docs/RoadMap.md` 有另一会话的未提交改动，本 change 不碰。

## Goals / Non-Goals

**Goals:**

- 单聊与群聊的输入区旁各有一个同类小下拉（单聊 = 模板，群聊 = 发言人），高度/圆角/字号/标签形态一致；侧栏页脚不再有模板控件与群聊说明条。
- 模板切换失败的「阶段 + 候选名」在**输入区**可见，不再只挂在侧栏。
- 产品有自己的一套程序图标：同一份 SVG/PNG/ICO 资产，从 `identicon('Alias Agent')` 可复算；壳 exe / 窗口 / 托盘、Flutter Windows 程序、web 标签页都换掉默认图标。
- 每个行为改动都有能反映它坏掉的测试；文档与守卫同 change 落地。

**Non-Goals:**

- 不改 Flutter 主界面的模板下拉（`lib/main.dart` 的工具栏选择器属于 Flutter 应用自己的控件，本 change 只动 web）。
- 不新建"品牌/图标"能力（图标归 `desktop-shell` 与 `web-chat-screen`；输入区归 `web-chat-screen` / `web-management-ui` / `agent-group-chat`）。
- 不改 `session.switchTemplate` 的 RPC 语义、不改群成员模板编辑、不改 `group.send` 的发言人语义。
- 不做图标的多主题变体（浅色/深色/动画）、不做安装包图标（本项目没有安装包）、不改 Flutter 启动画面。
- 不碰 `TODO.md` / `RoadMap.md`，不新增 npm / NuGet / Dart 依赖。

## Decisions

### D1 输入区模板下拉：放 Composer 的独立工具行（在图片/文本框/发送这一行之上）

`Composer` 增加一个可选工具行：`<label>模板 <select data-testid="composer-template-select"></label>`，行容器 `flex items-center gap-2`，放在已有 `flex items-end gap-2`（图片按钮 + textarea + 发送）之上；失败提示放工具行之上。样式逐字复用 `GroupView` 的 `speaker-select` 形态：label `flex items-center gap-1 text-xs text-muted`，select `h-7 rounded-card border border-line bg-surface px-1 text-xs`（高度即 `h-7`，与发言人下拉同高）。

- 为什么不塞进图片按钮那一行：那一行已经有三个元素，窄屏（主区 `min-w-0`）再加一个下拉会把 textarea 压到不可用；独立一行不动既有三件套的几何，回归面最小。
- 为什么不把 `speaker-select` 抽成共享组件：群聊的发言人下拉有自己的空选项语义（`（不点名，仅触发反应）` / `（未选择）`）与成员数据源，抽组件会把两套语义硬揉在一起；本 change 只要求"同形态"，用同一组类名与令牌即可，测试断言同高同圆角。
- 备选：把模板下拉放侧栏页脚但向右对齐 —— 否决，用户明确要求挪到输入框边上且群聊侧栏要清空。

### D2 渲染口径（单聊 / 空选中 / 群聊 / 候选为空 / 当前值不在列表 / 断线）

- 渲染条件：`sessionSelected && templates.length > 0 && onSwitchTemplate !== undefined`。空选中（空聊天屏）不渲染；候选为空不渲染空下拉。
- 群聊：`ChatScreen` 根本不渲染（主区走 `GroupView`），因此群聊输入区天然没有；`GroupView` 不新增任何模板控件。
- 当前模板不在候选里（模板被删/改名）：仍然渲染它，option 文本 `<名>（不在列表）`，不假装不存在、不静默选第一个候选。
- 下拉的 `disabled` 复用 `Composer` 的 `disabled`（断线或未选中）；未选中已被渲染条件挡掉，因此等价于旧侧栏的 `disabled` 口径。
- 改选即调注入的 `onSwitchTemplate(value)`；组件不连 WebSocket、不发 RPC（RPC 与错误解析仍在 `App.tsx`）。

候选项的纯逻辑抽到 `web/src/manage/templateSelector.ts`（`templateOptions(templates, current)` + `shouldRenderTemplateSelector(sessionSelected, templates)`），vitest 覆盖「当前值不在列表」「空候选」「顺序保持」。为什么抽：这部分是能纯函数判定的口径，放组件里只能靠 puppeteer 验，贵且脆；与 `manage/logic.ts` 的既有分层一致。

### D3 props 链：App → ChatScreen → Composer；SessionList 去模板职责

- `SessionList` 删除 `templates` / `currentAgentType` / `onSwitchTemplate` / `switchFailure` 四个 props，以及页脚整个 `(templates.length > 0 || switchFailure || currentIsGroup)` 区块、`formatSwitchFailure` 导入与 `currentSession`/`currentIsGroup` 计算（模板相关）。页脚槽只剩 `ChatShell` 的 `sidebarFooter`（全局设置 + 用户头像），不再自己画页脚。
- `ChatScreen` 新增可选 props：`templates`、`currentAgentType`、`onSwitchTemplate`、`switchFailure`，原样透传给 `Composer`；未注入时 `Composer` 不渲染下拉（别的宿主/挂架不受影响）。
- `App.tsx` 把四个值改传到 `ChatScreen`；`switchFailure` 的清理时机保持现状（选中/新建/删除/开始下一次切换时清空），不改状态机。
- 测试挂架 `web/test/harness/main.tsx` 按同一接线改：`ChatScreen` 收四个 props，`SessionList` 不再收。

### D4 切换失败提示：留在输入区、保留 testid 与文案格式

`switch-failure` 从 `SessionList` 页脚移到 `Composer` 的 `footer` 内（工具行之上），文案仍由 `formatSwitchFailure()` 生成（含阶段与候选名）。给 `Composer` 的 `<footer>` 加 `data-testid="composer-footer"`，使 e2e 能断言"提示在输入区、不在侧栏"。提示的显示/清理仍由 `App.switchFailure` 单一状态驱动，不新增第二份错误状态。

### D5 图标算法与几何：48 单位设计画布 + 4×4 超采样

- 算法：复用 `identicon.ts` 的语义（同一 FNV-1a 32、同一 `(hash >>> i) & 1` 取 15 格、同一镜像、同一 `(hash >>> 0) % 3` 取色），种子原样 `'Alias Agent'`。golden：哈希 `0x4411BCF6`、colorIndex `0`、网格 5 行为 `.###.` / `.###.` / `##.##` / `.###.` / `##.##`。
- 几何（48×48 设计画布，按输出尺寸等比缩放）：圆角底铺满画布，圆角 = `radii.panel`（48 画布上的 12）；网格内容区四周内缩 = `spacingScale[1]`（8），得到 32×32 内容区、5×5 每格 6.4 单位；填充格为整格方块（与 `Avatar.tsx` 的 1×1 rect 同口径，无格间距）。
- 颜色：圆角底 = `appIconBackground`（`#0F172A`，用户 2026-11-27 拍板的图标深色底，登记进 `web/src/tokens.ts` 的具名常量并注明出处）；填充 = `avatarTints[hash % 3]`（本种子即 `avatarTints[0]` = accent）。圆角外 alpha=0（透明角）。
- 光栅化：每个输出像素做 4×4 子采样求圆角覆盖率与格覆盖率，得到抗锯齿边缘；16px 下网格仍可辨（视觉验收核对）。
- **深色底的口径**：TODO 草稿的 `#0F172A` 不是现有 UI 调色板里的值（`palette.bg` 是 `#0b0f19`）；本 change **保留用户拍板的 `#0F172A`**，但把它登记为 `tokens.ts` 的具名常量 `appIconBackground`（带出处注释），而不是在生成器里写裸 hex —— 既不改用户已确认的观感，也不产生第二份颜色。它只服务图标，不参与界面 CSS 的 `@theme` 对照（`tokens.test.ts` 的调色板逐项比对只覆盖 `palette` 对象）。

### D6 生成器：Node 零依赖脚本，ICO 用 32bpp BMP 帧

- `scripts/generate_app_icon.mjs`（ESM，只用 Node 内置 `node:fs` / `node:path` / `node:zlib` / `node:crypto`）：
  1. 常量块：seed、颜色（与 `tokens.ts` 同值的副本）、画布/圆角/内缩（注明令牌出处）；FNV-1a/网格 15 行实现（脚本无法 import TS，见风险）。
  2. 生成 SVG（固定格式、确定性）。
  3. 光栅化 16/32/48/256 → RGBA → 用 `zlib.deflateSync` + 自写 CRC32 写 PNG（每行 filter 0）。
  4. 用同一份 RGBA 生成 ICO：4 个 32bpp BMP 帧（BITMAPINFOHEADER，高度×2 含 AND 掩码；alpha=0 处掩码置 1），不依赖 PNG-in-ICO 的运行时支持（`System.Drawing.Icon` / Win32 资源编译器 / Flutter runner 都走 BMP 帧）。
  5. 写 `assets/brand/`（SVG、ICO、四张 PNG）与拷贝 `web/public/favicon.svg`、`windows/runner/resources/app_icon.ico`；打印每个文件的尺寸与 sha256。
- 为什么是 Node：仓库已用 Node 构建 web，零新增依赖；`node:zlib` 能直接写 PNG。备选（PowerShell + `System.Drawing`）只能在 Windows 跑、且 `Icon.Save` 难做多尺寸 ICO；备选（Dart）没有内置 PNG 编码、要引 `image` 包（违反不新增依赖）；备选（`vite-node`/`tsx` 直接 import TS）依赖传递安装的 runner，不稳定。
- 确定性：无时间戳/随机数；同一份输入重复运行，产物逐字节不变（任务里用 `git status --short` 对生成路径验证）。

### D7 资产位置与拷贝链

- **唯一源**：`assets/brand/alias-agent-icon.svg`、`alias-agent-icon.ico`、`alias-agent-icon-{16,32,48,256}.png`（入库）。
- **集成点用拷贝**，避免跨目录引用的构建路径问题：`web/public/favicon.svg`（Vite 复制进 `dist/`）、`windows/runner/resources/app_icon.ico`（`Runner.rc` 已引用，Flutter 构建自动嵌入）。壳不拷贝：csproj 直接引用 `..\..\assets\brand\alias-agent-icon.ico` 作 `ApplicationIcon` 与内嵌资源。
- 拷贝的一致性由测试守卫（字节相等），不靠"记得同步"。

### D8 壳集成：`ApplicationIcon` + 内嵌资源 + 单一加载器

- csproj：`<ApplicationIcon>..\..\assets\brand\alias-agent-icon.ico</ApplicationIcon>`（exe 的 Win32 图标），并 `<EmbeddedResource Include="..\..\assets\brand\alias-agent-icon.ico" LogicalName="AliasAgent.Desktop.app.ico" />`（运行期托盘/窗口用，自包含发布不依赖盘上文件）。
- 新增 `shell/AliasAgent.Desktop/AppIcon.cs`：`internal static Icon Load()` 从 `typeof(AppIcon).Assembly` 读内嵌流，缓存字节、每次调用返回新的 `Icon`（调用方各自持有生命周期）；资源缺失抛 `InvalidOperationException` 并点名 logical name，**不回落** `SystemIcons.Application`（静默回退会让"图标换好了"变成假象）。为了让"缺资源显式失败"可被单测命中，再暴露一个测试接缝 `internal static Icon LoadFrom(Stream? stream)`：`Load()` 只是把 `GetManifestResourceStream(kResourceName)` 的结果交给它；`stream` 为 null 时抛同一个点名 `kResourceName` 的异常（xunit 直接调 `LoadFrom(null)`，不需要真删资源）。
- `ShellApplication.CreateTray()` 的 `Icon = SystemIcons.Application` 改成 `Icon = AppIcon.Load()`；`MainForm` 构造里设 `Icon = AppIcon.Load()`。
- 为什么不复制 ico 到输出目录再按路径读：自包含单文件/发布目录形态下多一份文件、且路径随发布目录变；内嵌资源只跟程序集走。

### D9 web favicon：只做 SVG（不做 `/favicon.ico`）

`web/index.html` 增加 `<link rel="icon" type="image/svg+xml" href="/favicon.svg" />`；文件在 `web/public/favicon.svg`（Vite 原样复制进 `dist/`）。**不**放 `favicon.ico`：核心静态服务 `_contentTypeFor` 对 `.ico` 落到 `application/octet-stream`（`lib/core/headless_core.dart` 现有分支只有 svg/png/jpg/webp 等），而 SVG 有正确的 `image/svg+xml`；WebView2/Chromium 支持 SVG favicon，无需为 `.ico` 再改核心 MIME 表。备选：给静态服务补 `.ico` MIME 并放 ico —— 会扩大本 change 的 RPC/静态服务面，且无收益。

### D10 测试分层与"红"的构造

| 行为 | 层 | 路径 | 怎么红 |
|---|---|---|---|
| 模板下拉候选口径（不在列表、空候选、顺序） | 纯逻辑 vitest | `web/src/manage/templateSelector.test.ts` | 模块不存在 / 结果不含「（不在列表）」/ 顺序被重排 |
| 单聊输入区有下拉、侧栏无、空选中无、失败提示在输入区、与发言人下拉同高 | 真实布局 puppeteer | `web/e2e/layout.mjs`（真实 `web/dist` 或 harness） | `composer-template-select` 不存在 / 侧栏仍有 `template-select` / 失败提示不在 `composer-footer` / 高不是 28 |
| 群聊无会话模板入口、发言人下拉仍在且同高、无 `session.switchTemplate` | puppeteer | `web/e2e/group.mjs` | 页面上仍有 `template-select` / `group-template-note` / 选模板发出 RPC |
| 图标种子→哈希/网格/几何/SVG oracle | 纯逻辑 vitest | `web/src/brand/appIcon.test.ts` | 哈希/掩码/颜色/几何任一不符 |
| 已入库资产与算法一致（SVG/ICO/PNG/favicon） | 资产守卫 vitest | 同上 | SVG 与 oracle 不等 / ICO 缺帧 / 角不透明 / 无 accent 像素 / favicon 与源不一致 / index.html 无 link |
| 壳图标加载与 csproj 指向 | C# xunit | `shell/test/AliasAgent.Desktop.Tests/AppIconTests.cs` | `AppIcon.Load()` 抛错 / 图标无 accent 像素 / csproj 没 `ApplicationIcon` |
| Flutter 程序图标与品牌资产一致 | Dart 单测 | `test/unit/app_icon_test.dart` | `app_icon.ico` 与 `assets/brand/...ico` 不逐字节等 / 帧尺寸缺 16/32/48/256 |
| 文档入口与图标口径 | Dart 文档守卫 | `test/unit/web_management_docs_test.dart`、`group_docs_test.dart`、`desktop_shell_docs_test.dart` | 文档仍写旧入口/旧"系统默认图标"限制 |
| 图标观感（16px 可辨、无糊边/无白底） | 视觉验收 | `assets/brand/*.png` + `read_image` | 图里 16px 网格糊成一团 / 出现白底 / 圆角外有底色 |

- 壳 exe 的 `ApplicationIcon` 是 MSBuild 的标准行为，结构守卫（csproj 指向文件存在）+ 构建后 `Icon.ExtractAssociatedIcon` 抽查共同覆盖；Flutter 的 `Runner.rc` 是既有引用，只守卫资源文件内容（不跑完整 `flutter build windows` 以免把一个观感改动拖成构建大任务）。
- 视觉验收用 `read_image` 读 4 张 PNG（主循环/执行者可跑，无需用户参与、无需开窗）。

### D11 文档与能力归属

- 能力归属：模板入口归 `web-chat-screen`（输入区）与 `web-management-ui`（侧栏职责收缩），群聊入口拒绝归 `agent-group-chat`；图标归 `desktop-shell`（桌面程序产物与壳）与 `web-chat-screen`（favicon）。**不新建能力**：图标资产是壳/Flutter/web 三个既有界面的共同来源，但生成契约只有一份，写在 `desktop-shell` 的「品牌程序图标」里；Flutter 主程序的 `runner/app_icon.ico` 作为该条的一个集成点（同一个 Windows 桌面上的产品程序产物），理由与边界写进该条正文。
- 文档：`web-management.md`（会话管理表里的「切换模板」行与开场句）、`group-chat.md`（"会话列表底部的模板下拉在群聊打开时禁用"整句改成"群聊没有会话级模板入口，模板在成员编辑里改"）、`desktop-shell.md`（托盘/窗口/程序图标；删掉「托盘用系统默认图标：首版不做专属美术资源」这条已知限制）；`web-core-shim.md` 只在确有旧入口描述时改（当前只写"见 web 管理屏"，不需要动）。
- 守卫：先改对应 `test/unit/*_docs_test.dart` 的锚点（正向新锚点 + 负向旧句）并跑红，再改文档跑绿；不动其它断言。

## Risks / Trade-offs

- **[脚本无法 import `identicon.ts`，算法有两份]** → 脚本内联 15 行算法是不得已（Node 不能直接跑 TS）；`web/src/brand/appIcon.test.ts` 用 golden（hash/掩码/颜色）与「已入库 SVG 必须等于 TS oracle」两条把漂移变红；改 `identicon.ts` 的取位/取色语义时两边必须一起改，否则测试红。
- **[生成器里的颜色是 `tokens.ts` 的副本]** → vitest 守卫逐值比对 `appIconBackground` / `avatarTints[0]` / `radii.panel` / `spacingScale[1]`；改令牌不重生成 ⇒ 红（这是刻意的：图标要跟产品令牌同色）。
- **[BMP-in-ICO 体积较大（256 帧约 256KB）]** → 换来 `System.Drawing.Icon` / 资源编译器 / Flutter runner 的兼容性；图标是静态入库资产，体积可接受。备选 PNG-in-ICO 被否决（旧 .NET 的 Icon 解析对 PNG 帧支持不一致）。
- **[Node 版本升级可能改变 zlib 输出字节]** → 生成器只在改图标设计时跑；重复运行确定性的验收在同一环境；跨版本若字节变化，`git status` 会显示，重新生成并核对视觉即可。
- **[16px 下 5×5 网格 + 圆角可能糊]** → 4×4 超采样 + 圆角外透明；视觉验收专门读 16px 图；若不清晰，退回"16px 用简化几何"属于设计变更，需重新拍板（本 change 不预做）。
- **[移动模板下拉破坏既有 e2e / 文档锚点]** → 任务按"先改断言跑红、再改实现跑绿"执行，并先 `.replace` 旧断言而不是删除用例；文档守卫先加新锚点/负向旧句。
- **[壳 `ApplicationIcon` 路径跨目录]** → 相对 csproj 目录的 `..\..\assets\brand\...`；xunit 读 csproj 解析路径并断言文件存在，避免"写了但指空"。
- **[`MainForm.Icon` 在测试里构造 Form]** → 既有测试已 `new MainForm(...)` 作为接缝（不显示窗口、不初始化 WebView2）；设置 Icon 不创建句柄，安全。像素断言用 `Icon.ToBitmap()` 的中心/角点采样与 accent 像素计数，不逐像素比图（避免 AA 敏感）。
- **[不跑完整 Flutter Windows 构建，Flutter exe 的图标只做结构/资产守卫]** → 设计上接受；`Runner.rc` 的 `IDI_APP_ICON` 引用是既有事实，资源替换即生效；在验收记录里如实写明"未构建 Flutter exe 目视图标"。

## Migration Plan

- 无数据迁移、无配置键变更、无 RPC 变更；部署即替换静态资产与重新构建壳/Flutter 程序。
- 回滚：`git revert` 本 change 的提交即可；图标是入库资产，Flutter 默认 logo 可从 git 历史恢复。web 侧旧入口能通过恢复 `SessionList` 页脚与删除 `Composer` 下拉回退（无数据库影响）。
- 顺序：先 web（A）后图标（B），最后文档与全量校验；图标生成脚本产出后资产入库，壳与 Flutter 只引用。

## Open Questions

- 无。图标深色底保留用户拍板的 `#0F172A`，登记为 `tokens.ts` 的 `appIconBackground`（带出处）；若之后想改成界面 bg（`palette.bg`），改这一个令牌并重跑生成脚本即可。
