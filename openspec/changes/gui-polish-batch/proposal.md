## Why

两条已经攒批的小改动（`TODO.md` 的「输入区/侧栏小 UI 精修」与「程序图标」）都是**观感一致性**问题，单独立 change 不划算，一起做才能把「单聊与群聊输入区手感一致」和「产品有自己的标识」一次收口：

- web 的模板切换下拉长在**会话侧栏页脚**，而群聊输入区的「发言人」下拉长在**输入框旁** —— 同样是「给这一条消息选个 agent」的控件，位置与手感却不一致；群聊打开时侧栏那个下拉只 `disabled` 不隐藏，还额外挂一句说明，是明确的 clutter（用户实测指出）。
- 产品目前三处都没有自己的标识：Flutter Windows 程序 `windows/runner/resources/app_icon.ico` 实读是 **Flutter 默认 logo**；桌面壳托盘/窗口用 `SystemIcons.Application` 系统默认（`desktop-shell` 首版明写不做美术资源）；web `index.html` 没有 favicon。头像已经有产品自己的 identicon 语言，程序图标却还是别人的。

用户 2026-11-25 要求「多攒几个一起修比较划算」、2026-11-27 已拍板图标设计方向（沿用头像 identicon 算法对 `Alias Agent` 求哈希），因此现在把这两条并成一个 change。

## What Changes

### A. 输入区 / 侧栏小 UI 精修（TODO「输入区/侧栏小 UI 精修」）

- 单聊模板选择器从**会话侧栏页脚**移到**单聊输入区**（`web/src/components/Composer.tsx`）：label + `h-7` 小下拉，样式与群聊 `GroupView` 的 `speaker-select` 同形态，使「单聊输入框旁 = 模板下拉」「群聊输入框旁 = 发言人下拉」手感一致。
- **BREAKING（界面入口变更）**：侧栏页脚（`web/src/components/SessionList.tsx`）的模板选择器**整条移除**；群聊侧的 `group-template-note` 一并移除（群聊模板由各成员决定这一事实仍写在成员编辑处与文档里，不再作为侧栏说明条）。页脚只剩全局设置菜单 + 用户头像块。
- 模板切换失败的「阶段 + 候选名」提示（`switch-failure`）从侧栏页脚跟着挪到**输入区附近**；切换成功/失败的状态语义不变。
- 群聊发送区**保持**现有的「发言人」下拉，MUST NOT 把会话模板下拉带进群聊输入区（群聊没有会话级模板）。
- 未选中任何会话（空聊天屏）或模板候选为空时不渲染模板下拉，输入区不出现空下拉。

### B. 程序图标（TODO「程序图标」）

- 新增**可复算**的图标生成脚本：复用产品 identicon 算法（FNV-1a 32 → 低 15 位定 5×5 镜像网格 → `(h >>> 0) % 3` 取 `avatarTints`），种子 `'Alias Agent'` → 哈希 `0x4411BCF6`、colorIndex 0 = `#38BDF8`、网格 `.###./.###./##.##/.###./##.##`；产出 SVG 源 + 多尺寸 PNG（16/32/48/256）+ 多尺寸 `.ico`（同一组尺寸）。**不引外部美术资源、不新增依赖**。
- 资产入库（`assets/brand/`）：SVG 源、ICO（壳 exe 资源、Flutter runner 程序图标都用它）、各尺寸 PNG（预览与像素守卫用）。
- 壳集成（`shell/AliasAgent.Desktop/`）：csproj `ApplicationIcon` 指向品牌 ICO 并内嵌为资源；新增图标加载器；`NotifyIcon.Icon`（托盘）与 `MainForm.Icon`（窗口/任务栏）都改用品牌图标，**MUST NOT** 再落到 `SystemIcons.Application`。
- Flutter 程序集成：`windows/runner/resources/app_icon.ico` 替换为同一份品牌 ICO（`Runner.rc` 已引用该文件，Flutter exe / 窗口 / 任务栏随之生效），**MUST NOT** 留 Flutter 默认 logo。
- web favicon：`web/index.html` 增加图标 link，静态文件随 Vite `public/` 一起产出；图标与桌面程序同源。
- 图标几何/颜色取产品令牌（`web/src/tokens.ts` 的 `avatarTints[0]` / `palette.accent`、`appIconBackground`（`#0F172A`，用户拍板的图标深色底）、`radii.panel`、间距 scale），不写裸 hex / 任意数字。

### C. 测试与文档（同 change）

- A：`web/src/manage/` 的纯逻辑（下拉候选与「当前值不在列表」口径）走 vitest；真实布局/交互（单聊输入区有模板下拉、侧栏页脚没有、群聊无 clutter、切换失败提示在输入区、样式与 `speaker-select` 同高）走 puppeteer e2e。
- B：identicon 哈希/网格/几何的纯逻辑与「已入库资产与算法一致」守卫走 vitest；ICO 结构/像素与 Flutter 默认图标的差异守卫；壳侧新增 xunit 用例（图标加载器、csproj `ApplicationIcon` 指向、`MainForm.Icon` 非系统默认）；Flutter 侧 `test/unit` 守卫 `app_icon.ico` 与品牌资产逐字节一致。
- 文档同 change 更新：web 管理屏 / 群聊的模板切换入口位置，桌面壳的图标说明与已知限制；文档守卫落成能失败的断言。

## Capabilities

### New Capabilities

（无：图标归既有 `desktop-shell`（桌面程序产物与壳）与 `web-chat-screen`（web 页图标），不新建能力；输入区/侧栏归 `web-chat-screen` / `web-management-ui` / `agent-group-chat`。）

### Modified Capabilities

- `web-chat-screen`: 单聊模板选择器从会话侧栏移到输入区并在群聊打开时不再出现（替换「群聊打开时模板选择器禁用并说明」）；切换失败提示位置改为输入区；新增 web favicon 的页面契约。
- `web-management-ui`: 会话侧栏的交互不再包含模板切换（新建/删除/重命名仍留）；切换失败「阶段 + 候选名」提示的落点改到输入区，侧栏页脚只剩全局设置菜单 + 用户头像。
- `agent-group-chat`: 明确群聊**没有会话级模板选择器**（成员模板只在成员名单/成员卡片编辑），且单聊模板下拉不得出现在群聊发送区；现有「发言人」下拉形态作为单聊模板下拉的对齐基准（行为不变）。
- `desktop-shell`: 新增「品牌程序图标」——产品 identicon 生成资产，壳 exe/窗口/托盘与 Flutter Windows 程序产物改用品牌图标（替换首版「系统默认图标 / 不做美术资源」的口径）。

## Impact

- **web**：`web/src/components/Composer.tsx`（新 props + 下拉 + 失败提示）、`SessionList.tsx`（删页脚模板控件与群说明）、`ChatScreen.tsx`（透传 props）、`App.tsx`（模板/当前值/失败状态改道输入区）、`web/src/manage/`（下拉候选纯逻辑）、`web/src/tokens.ts`（新增图标深色底令牌 `appIconBackground`）；`web/test/harness/main.tsx`（测试挂架同步接线）、`web/e2e/layout.mjs` / `web/e2e/group.mjs`（断言改口径 + 新用例）；新增 `web/src/manage/*.test.ts` 与 `web/src/brand/`（图标纯逻辑与资产守卫）。
- **web 静态资源**：`web/index.html`、新增 `web/public/favicon.svg` / `web/public/favicon.ico`。
- **图标工具链**：新增 `scripts/generate_app_icon.mjs`（Node 零依赖：FNV-1a/网格 → SVG/PNG/ICO）；新增 `assets/brand/`（SVG、ICO、16/32/48/256 PNG）。
- **桌面壳（C#）**：`shell/AliasAgent.Desktop/AliasAgent.Desktop.csproj`（`ApplicationIcon` + 内嵌资源）、新增 `AppIcon.cs`、`ShellApplication.cs`（托盘）、`MainForm.cs`（窗口图标）；`shell/test/AliasAgent.Desktop.Tests/` 新增用例。
- **Flutter Windows 程序**：`windows/runner/resources/app_icon.ico` 替换（`Runner.rc` 无需改）。
- **文档**：`Docs/user-guide/web-management.md`、`group-chat.md`、`desktop-shell.md`（必要时 `web-core-shim.md`）；`test/unit/web_management_docs_test.dart`、`group_docs_test.dart`、`desktop_shell_docs_test.dart`、新增 `test/unit/app_icon_test.dart`。
- **不改**：`TODO.md` / `Docs/RoadMap.md`（另一会话有未提交改动，且本 change 不负责勾 TODO）；不新增依赖；不改 Flutter 聊天界面里的模板下拉（那是 Flutter 主界面自己的控件）。
