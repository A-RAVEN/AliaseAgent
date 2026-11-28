## ADDED Requirements

### Requirement: 品牌程序图标（Windows 程序产物与壳）

**图标来源**：产品程序图标 SHALL 由产品自己的 identicon 算法生成（与 `web/src/avatars/identicon.ts` 同一套：FNV-1a 32 位哈希 → 位 0..14 决定 5×5 横向镜像网格的 15 个独立格 → `(hash >>> 0) % 3` 取档），种子 SHALL 是原样字符串 `'Alias Agent'`（不 trim、不改大小写）。该种子的 golden 值 SHALL 是：哈希 `0x4411BCF6`、颜色索引 `0`、网格 `.###.` / `.###.` / `##.##` / `.###.` / `##.##`。MUST NOT 使用外部美术资源，MUST NOT 另画一个与身份图案无关的图形。

**几何与颜色**：图标 SHALL 在 48×48 设计画布上定义，颜色与几何 SHALL 取自具名常量并与 `web/src/tokens.ts` 同值（由测试逐值比对）：深色圆角底取 `appIconBackground`（`#0F172A`，用户拍板的图标深色底，登记在 `web/src/tokens.ts` 并注明出处）、圆角取 `radii.panel`（48 画布上的 12）、网格内容区四周内缩取 `spacingScale[1]`（8）、填充色取 `avatarTints[hash % 3]`（本种子即 `avatarTints[0]` = 产品 accent）；生成器与集成点里 MUST NOT 出现裸 hex 或任意间距数字。圆角外 SHALL 透明（alpha=0），16px 缩放下 5×5 网格 SHALL 仍可辨。

**产物**：SHALL 入库 SVG 源、16/32/48/256 四档 PNG 与同一组尺寸的 `.ico`。`.ico` SHALL 使用 32bpp BMP 帧（含 AND 掩码），MUST NOT 依赖 PNG-in-ICO 的运行时支持（`System.Drawing.Icon`、Win32 资源编译器与 Flutter runner 需能直接读取）。

**生成**：SHALL 由一个零依赖的仓库脚本生成（`scripts/generate_app_icon.mjs`，只用 Node 内置模块），可重复执行且结果确定：同一输入连跑两次，产物逐字节不变。MUST NOT 为此新增 npm / NuGet / Dart 依赖。

**壳集成**：csproj SHALL 用 `<ApplicationIcon>` 把品牌 ICO 作为 exe 的 Win32 图标，并把同一份 ICO 内嵌为程序集资源；托盘图标（`NotifyIcon.Icon`）与窗口图标（`MainForm.Icon`）SHALL 经同一个加载器读取该内嵌资源，MUST NOT 落到 `SystemIcons.Application` 或其它系统默认图标。内嵌资源缺失时加载器 SHALL 显式失败并点名资源名，MUST NOT 静默回退成系统默认图标。

**Flutter Windows 程序产物**：Flutter 主程序的 `windows/runner/resources/app_icon.ico` SHALL 是同一份品牌 ICO（`Runner.rc` 的 `IDI_APP_ICON` 已引用它，替换文件即决定 exe / 窗口 / 任务栏图标），MUST NOT 保留 Flutter 默认 logo。

#### Scenario: 图标可从种子复算

- **WHEN** 按 identicon 算法对 `'Alias Agent'` 计算哈希、颜色索引与 15 位掩码
- **THEN** 得到 `0x4411BCF6` / `0` / 网格 `.###./.###./##.##/.###./##.##`；入库的 SVG 的格位置与颜色与该结果逐项一致

#### Scenario: 生成器重复执行产物不变

- **WHEN** 连续运行两次生成脚本
- **THEN** `assets/brand/` 下的 SVG/PNG/ICO 与 `web/public/favicon.svg`、`windows/runner/resources/app_icon.ico` 在第二次运行后逐字节不变（工作区不出现新差异）

#### Scenario: 壳窗口与托盘用品牌图标

- **WHEN** 壳创建托盘图标与主窗口
- **THEN** 两者的 `Icon` 都来自品牌内嵌资源（`Icon.ToBitmap()` 里能取到 accent 像素、不是 `SystemIcons.Application` 的系统默认图），窗口任务栏与托盘显示同一图案

#### Scenario: 图标资源缺失显式失败

- **WHEN** 程序集里找不到品牌图标的内嵌资源
- **THEN** 加载器抛出点名资源名的可归因错误，壳不以系统默认图标继续运行（不静默回退）

#### Scenario: Flutter 程序图标是品牌资产

- **WHEN** 检查 `windows/runner/resources/app_icon.ico`
- **THEN** 它与 `assets/brand/` 的品牌 ICO 逐字节相同，含 16/32/48/256 四档帧，不是 Flutter 默认 logo

#### Scenario: 壳 exe 的 ApplicationIcon 指向品牌 ICO

- **WHEN** 读壳的 csproj
- **THEN** `ApplicationIcon` 指向存在的品牌 ICO（相对 csproj 路径可解析），且同一文件被声明为内嵌资源；构建出的 exe 关联图标不是系统默认图
