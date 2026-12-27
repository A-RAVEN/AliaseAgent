# chat-reference-preview Specification

## Purpose

规定聊天中的文件和网页引用如何显示、打开与预览，以及用户在右侧面板中阅读本地工件和操作单文件 HTML 报告时的访问范围。
## Requirements
### Requirement: 引用以可读标签呈现并保留原目标

聊天发言 SHALL 用可聚焦的行内控件呈现文件和 HTTP(S) 引用。文件引用显示文件图标和作者给出的标题，缺少描述性标题时使用文件名及可选行号。网页引用显示标题，无标题的完整网址显示域名。用户 SHALL 能查看完整目标。正文布局 SHALL 容纳超过气泡宽度的编码网址或文件路径。

#### Scenario: 新闻简报同时引用报道和底稿

- **WHEN** 发言包含命名新闻链接、一条有很长编码路径的裸 HTTPS 地址，以及标题为「合并简报及核查底稿」的本地 Markdown 链接
- **THEN** 气泡分别显示新闻标题、域名和底稿标题，三者均可操作，气泡宽度与聊天区域相适应

#### Scenario: 同一路径出现在引用和命令中

- **WHEN** 正文给出裸路径 `C:/work/src/main.ts:42`，命令示例也在代码块或行内代码中包含该路径
- **THEN** 正文引用显示为「main.ts:42」，命令示例保留可逐字复制的内容

### Requirement: 点击文件在右侧打开只读预览

应用 SHALL 在点击受支持的文件引用后打开右侧面板，按当前文件内容显示文本、代码、Markdown 或本地 HTML。用户 SHALL 能查看和复制完整路径，关闭后回到原发言。预览切换 SHALL 保证最后选中的文件、加载状态与错误信息相互对应。

#### Scenario: 预览 Markdown 底稿和代码

- **WHEN** 用户先打开底稿，再打开指向代码第 42 行的引用
- **THEN** 底稿的标题和列表得到渲染，随后同一面板显示带行号且保留缩进的代码并定位到第 42 行；关闭后原会话、滚动位置和输入草稿仍保留

#### Scenario: 打开文本和本地 HTML

- **WHEN** 用户分别打开保留空行的文本文件、含标题和表格的本地 HTML 文件
- **THEN** 文本按原有空白呈现，无脚本 HTML 按原有标题和表格结构排版

#### Scenario: 文件打不开或预览不完整

- **WHEN** 文件已移动、当前视图无权读取、内容不支持预览或文件内容已改变
- **THEN** 面板显示相应原因；对仍可继续的部分内容说明当前范围和续读方式。无法继续时允许重新定位、关闭面板或选择其他引用

#### Scenario: 引用在文件开头两兆字节之后

- **WHEN** 用户点击大文本或代码文件中位于原 2 MiB 预览范围之外的有效行号
- **THEN** 面板 SHALL 一次定位到该行附近，保留原行号且能向前和向后读。CLI 可按同一引用和权限读取相同范围，连续页面没有乱码、遗漏或重复

#### Scenario: 文件替换或不完整 HTML

- **WHEN** 翻页前文件被替换、访问权限变化，或 HTML 只能部分取回
- **THEN** 不拼接不同版本，失权后拒绝继续读取。不完整 HTML 不执行脚本，不能为了定位而放松原有隔离

### Requirement: 单文件 HTML 支持隔离的脚本交互

用户点开完整且可解码的自包含 HTML 时，桌面版与网页版 SHALL 直接支持内嵌 JavaScript、样式、图片及数据驱动的页面内交互，无需启用设置。应用 SHALL 将执行范围限定在当前预览，阻止对其他文件、外网、本机服务、聊天数据和宿主接口的访问，以及外部导航、弹窗、下载或表单提交。预览状态 SHALL 仅存于此次打开期间。

#### Scenario: 操作单文件交互报告

- **WHEN** 用户点开含内嵌图表脚本和数据的报告，再选择另一个月份
- **THEN** 右侧图表按所选月份更新，聊天位置和草稿保留；关闭后重新打开时报告显示初始月份，磁盘文件内容保持原样

#### Scenario: 报告引用外部资源或请求应用权限

- **WHEN** 报告引用相邻脚本或 CDN，或尝试连接本机核心、读取父页面、调用桌面接口、提交表单、打开窗口或跳转到其他页面
- **THEN** 预览阻止这些访问和导航，系统浏览器不会打开，仍可阅读不依赖这些资源的部分并关闭面板

#### Scenario: 读取结果被截断

- **WHEN** HTML 超过预览读取上限，已读片段中包含完整的脚本标签
- **THEN** 面板以纯文本展示片段并说明文件过大，整段内容均不作为 HTML 解析或执行

### Requirement: 预览读取受会话和消息可见范围约束

核心 SHALL 在用户点击后依据会话、消息及其可见范围解析文件引用。相对路径以会话有效工作区为基准，本机绝对路径和解析到工作区之外的相对路径同样可读取，受控附件仍须与当前视图关联。读取 SHALL 限于可预览的本地普通文件，并校验链接解析后的实际位置。聊天加载、历史回放和鼠标悬停都不触发文件内容读取。

#### Scenario: 相对路径和中文文件名

- **WHEN** 群工作区里有 `资料/项目 简报.md`，公开消息用 Markdown 的尖括号目标引用它
- **THEN** 用户从总视图或该成员的发言中点击都能看到同一文件，详情显示解析后的完整路径

#### Scenario: 切换会话或成员时仍有读取在途

- **WHEN** 用户切换会话或成员视图后，上个视图的文件请求才完成，或请求引用了另一会话的消息、另一成员的私有消息或未绑定的受控附件
- **THEN** 新视图不会显示上一请求的内容；越权请求不返回文件字节

### Requirement: 外部来源由浏览器打开

对于 HTTP(S) 网页，Windows 桌面应用 SHALL 将原始目标交给系统浏览器，浏览器版 SHALL 在新标签页打开。完整的查询参数与片段 SHALL 保留。外部导航仅由用户主动点击触发。

#### Scenario: 打开带查询参数的报道

- **WHEN** 用户点击报道标题或短域名
- **THEN** 浏览器收到原始网址，聊天仍停留在原处，右侧本地文件预览不会被该网址占用

### Requirement: 文件预览复用可调分隔线并独立记忆宽度

宽屏文件预览 SHALL 采用 `chat-panel-layout` 的分隔线及其预览宽度偏好。在一个已打开的预览中调整宽度 SHALL 保留当前文件、代码定位及 HTML 报告的交互状态。

#### Scenario: 调整正在操作的报告

- **WHEN** 用户在群聊右侧报告中选中二月，再拖宽预览并松开鼠标
- **THEN** 聊天和报告均可见，报告仍显示二月；关闭后原群信息宽度和消息阅读位置恢复。窄屏继续用覆盖预览并可返回原发言

### Requirement: 输入区主动粘贴视频与普通路径引用分离

本机桌面输入区 SHALL 对用户主动粘贴的、边界明确的本地 MP4 路径提供发送前可见的视频草稿和保留原文的选择。本机明确键入、粘贴或选择的文件适用同一导入规则，MUST NOT 因文件位于工作区外增加拦截或确认。普通引用仍按原有点击流程处理。MUST NOT 在加载聊天、消息重放、悬停、渲染其他成员发言或接收远程文字时根据路径读盘。

#### Scenario: 问题里带有引号包围的本机视频路径

- **WHEN** 桌面用户在输入区写下“你能看到这个视频吗”，粘贴带引号的本机绝对 MP4 路径，或粘贴仅含这句提问和一个明确带引号路径的整句
- **THEN** 在可信来源和文件校验通过后保留提问并出现可移除的视频草稿，文件名含空格、中文和大写扩展名同样可识别。发送前可以播放或切换为仅发原文

#### Scenario: 不把文本当作文件读取授权

- **WHEN** 路径只出现在代码、命令示例、旧消息、Agent 输出、远端文本、普通 `group.send.text` 中，或指向 URL、网络共享、设备路径
- **THEN** 不导入文件，不生成视频 ID，不触发解码、模型请求或新的文件访问权限。普通可点击引用继续按原规则处理

#### Scenario: 导入时发生编辑或切群

- **WHEN** 路径被删除、改为纯文字、切换群或草稿已变化，旧导入请求随后完成
- **THEN** 旧结果不能覆盖当前草稿或附到其他群。取消挂载且未被引用的临时对象回收，已有聊天内容和用户文件不变

### Requirement: 中文提问紧邻本机盘符时识别视频

桌面草稿 SHALL 识别用户主动输入的短中文提问与唯一明确本机 MP4 绝对路径的边界。允许无空格和引号，保留既有路径、可信输入及内容校验。

#### Scenario: 中文后紧跟盘符

- **WHEN** 在本机可信输入区输入“你能看到这个视频吗E:/资料/演示 1.MP4”，文件可读且校验通过
- **THEN** 提问完整保留，只出现一张可播放的附件卡，可取消或恢复原文。发送附件时不把识别出的本机路径重复当正文

#### Scenario: 非主动输入或有歧义

- **WHEN** 路径出现在旧消息、模型回复、远程输入、普通发送参数、代码、命令、日志、网址、网络或设备路径、多路径文本中
- **THEN** 不因此读取文件。导入失败时说明影响并保留草稿，切群或改稿后旧请求不得改变当前输入

#### Scenario: 大视频和接收者能力

- **WHEN** 用户选择原片超过当前通道上限的视频，或接收成员只能查看抽帧
- **THEN** 按实际可用方式说明能否查看画面、听音频或需选择其他分析服务。仅差异显著时区分成员，不用固定大小阈值代替能力判断，未知时不许承诺已读取

### Requirement: StrictMode-safe worker bootstrap and explicit worker disposal in ReferenceHtmlPreview
`ReferenceHtmlPreview` SHALL NOT rely on a `{ once: true }` message listener in its sandboxed worker bootstrap iframe. Instead, the bootstrap iframe SHALL replace and terminate any previously spawned Web Worker and revoke its Blob URL upon re-initialization or explicit `{ dispose: true }` teardown from `useEffect` cleanup so React `<StrictMode>` double-mounts and prop changes neither drop preview renders nor leak Web Workers.

#### Scenario: ReferenceHtmlPreview renders cleanly after StrictMode double-effect and disposes worker on unmount
- **WHEN** `ReferenceHtmlPreview` mounts under React `<StrictMode>` (invoking effect setup, cleanup, and re-setup) or updates `html`
- **THEN** the second initialization message spawns a fresh sandboxed worker after terminating the previous one and revoking its Blob URL, and unmounting disposes the active worker cleanly.

