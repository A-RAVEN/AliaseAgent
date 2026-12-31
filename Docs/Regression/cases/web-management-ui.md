# web-management-ui

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-eb6bc3bb9980f954.6f17a3294fddd612 新建会话

**会话管理 RPC 与侧栏交互** · 主规格 / add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** 用户从列表打开建群草稿并确认
- **THEN** 通过 group.create 创建并选中完整群，可立即发消息，兼容调用 session.create 仍可使用

### S-0b428ffcf79f4214.7289bae0485d70da 删除会话需确认且守卫生效

**会话管理 RPC 与侧栏交互** · 主规格 / add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** 用户点删除并确认
- **THEN** 先弹确认；删除走 beginDelete 守卫（删除进行中拒绝切换、等待在途切换），清理上下文，侧栏移除；底层未证明排空时不假装删成功

### S-252d9eb9f580ce16.659d0cecbb488c8f 删除进行中切换被拒

**会话管理 RPC 与侧栏交互** · 主规格 / add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** session.delete 进行中调用 session.switchTemplate
- **THEN** 返回 deleting 阶段可归因拒绝，删除不得先于在途切换返回

### S-cbbab9e3afcac995.b71b71b2ddb47f81 重命名/删除不存在会话可归因

**会话管理 RPC 与侧栏交互** · 主规格 / add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** 对不存在的 sessionId 调 rename/delete
- **THEN** 返回可归因错误，不静默 no-op

### S-ca328b9b85ab5bc0.475cc84a7aae7df1 切换模板失败可归因

**会话管理 RPC 与侧栏交互** · 主规格 / add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** 用户从单聊输入区切换到预检失败的模板
- **THEN** 输入区显示失败阶段与候选名，旧实例与数据库不变，不静默退回 general

### S-492143bd3bb82078.2d769004f9b3be94 侧栏页脚职责分明

**会话管理 RPC 与侧栏交互** · 主规格

- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚保留设置与用户头像，连接入口独立于设置菜单，按终端显示「连接手机」或「当前电脑」。没有切换模板的常驻控件或群聊模板说明条

### S-492143bd3bb82078.0abd9c80fafdc8bb 侧栏页脚职责分明

**会话管理 RPC 与侧栏交互** · add-external-agent-prompt-and-feedback (MODIFIED)

- **WHEN** 用户打开任意会话（单聊或群聊）并查看会话侧栏页脚
- **THEN** 页脚保留设置与用户头像，连接入口独立于设置菜单，按终端显示「连接手机」或「当前电脑」；桌面本机模式额外提供独立的「复制 Agent 提示词」与「反馈问题」轻量入口（远程移动端隐藏）。没有切换模板的常驻控件或群聊模板说明条

### S-886a2b04781a643e.16f40d53888629f3 粘贴图片上传并发送（模态含 image）

**图片输入、上传、读取与渲染** · 主规格

- **WHEN** 模板 input_modalities 含 image，用户粘贴图片并发送
- **THEN** attachment.upload 落盘返回路径，agent.send 带附件，模型收到图片

### S-77fa78d9673a9192.c2384b97c3bc4748 模型未声明 image 时可见提示

**图片输入、上传、读取与渲染** · 主规格

- **WHEN** 模板 input_modalities 不含 image，用户贴图发送
- **THEN** 消息下方显示「图片未发送」可见提示行，不静默丢图

### S-805fc197ac358c05.cecd6e1348fb59ec 超限图片可归因拒绝

**图片输入、上传、读取与渲染** · 主规格

- **WHEN** 上传超过 kMaxImageBytes 的图片
- **THEN** 返回可归因错误（指明上限与出处），不静默截断

### S-721284e53d2685b5.586ca62b9d9830c3 历史图片可读取渲染

**图片输入、上传、读取与渲染** · 主规格

- **WHEN** 加载含附件的历史消息
- **THEN** 经 attachment.read 取字节渲染缩略图；文件丢失显示「图片已丢失」提示

### S-c6a9d37b04048e6e.b0ce8148a85f356b 占用环三瓣按 token 比例且整圈钳制

**上下文占用环详情与真实上下文视图** · 主规格

- **WHEN** 快照 breakdown 三段之和 ≤ 窗口
- **THEN** 三瓣弧度按 token 占比；当三段之和 > 窗口时累加到整圈为止、超出部分不画、tokens 数字保留原值

### S-7a88767af2ed1aa8.5abb473c118dd8a1 真实上下文视图

**上下文占用环详情与真实上下文视图** · 主规格

- **WHEN** 用户打开真实上下文视图
- **THEN** 显示 system/messages/tools 原始 JSON，可滚可复制，与 toRawJson 一致

### S-da7dbd0c7389b26a.4d6c80efef359a15 探测模型目录（provider 页）

**provider 管理与模型探测** · 主规格

- **WHEN** 用户对已存在 provider 点探测
- **THEN** provider.probe 返回 catalog+discovered_at 并写回；非标准端点/脏模型名可见、错误落盘路径回显

### S-42e78c12799c5a27.457d96bd41d080dc 密钥不明文且留空沿用

**provider 管理与模型探测** · 主规格

- **WHEN** 用户编辑 provider 改 base_url 但未重填密钥并保存
- **THEN** 沿用原密钥（不静默换成空串），界面不回显密钥明文

### S-3b79fd4610438add.3579511e8eee664d 删除被引用 provider 拒绝

**provider 管理与模型探测** · 主规格

- **WHEN** 删除被模板引用的 provider
- **THEN** 拒绝并显示引用它的模板名单

### S-8a98c9d2cbaf8e91.517cfb7855bab008 改名级联

**provider 管理与模型探测** · 主规格

- **WHEN** 改名 provider 并保存
- **THEN** 同一保存级联改写引用该 provider 的模板

### S-ed7ca67602d41bb1.7442d833bec0dbaa 编辑模板生效时机分两类

**agent 模板编辑** · 主规格

- **WHEN** 用户修改模板的 thinkingEffort 与 model 并保存
- **THEN** thinkingEffort 对运行中对话下一消息生效；model 只对之后创建/恢复的会话生效，运行中实例 model 不变；界面显示生效时机提示

### S-66d07a92dff257e4.86b4f0cbbceeb5b7 编辑 input_modalities 解锁图片

**agent 模板编辑** · 主规格

- **WHEN** 用户在模板编辑勾选 image 模态并保存
- **THEN** 该模板新会话接受图片输入（acceptsImages 为真）

### S-809b08fdbee1ef03.0a2195127fd10d56 保存保持配置完整

**agent 模板编辑** · 主规格

- **WHEN** 保存模板
- **THEN** 未开放编辑的受支持字段（命令超时/不可压缩要求/压缩参数等）原样保留，不静默丢失

### S-ad814d8a57ead80e.113633727c85e2b1 模板页上传头像

**agent 模板编辑** · 主规格

- **WHEN** 用户在模板页为模板「甲」选择一张图片并保存
- **THEN** 先发 `attachment.upload` 拿到路径，再发 `template.save` 且 payload 的 `avatarPath` 是同一个路径；模板页预览更新为该图，重拉 `template.list` 后该模板仍带头像

### S-c11892fcc48287bb.f55ccc8f8bba4e04 清除模板头像

**agent 模板编辑** · 主规格

- **WHEN** 用户点清除某个模板的头像并保存
- **THEN** `template.save` 的 payload 里头像为空串（`avatarPath: ''`，清除语义），写回后该模板的 `avatar_path` 键消失，模板页预览回到身份图案

### S-175737c2647404eb.8fbda8a6782d2bb5 没碰头像的保存不清空既有头像

**agent 模板编辑** · 主规格

- **WHEN** 用户只改一个有头像模板的模型并保存，编辑过程中没碰头像控件
- **THEN** `template.save` 的 payload 省略 `avatarPath`，写回后该模板的 `avatar_path` 与原来逐字一致

### S-947fd620a0c0ed4e.a45a578f0676c67a 新增模板不继承头像

**agent 模板编辑** · 主规格

- **WHEN** 用户在模板页新增一个模板并保存，没选头像
- **THEN** `template.save` 的 payload 省略 `avatarPath`，新模板没有 `avatar_path`，预览是身份图案（MUST NOT 沿用 general 的头像）

### S-9695d90619d3fcb2.29a696cb1f3ad33f 上传失败可归因且不丢选择

**agent 模板编辑** · 主规格

- **WHEN** 用户选择的文件超过单张上限、或文件头魔数不是支持的图片格式
- **THEN** 模板页显示可归因错误（点名上限或格式判定依据），既有头像不变，用户可重新选择

### S-7ae1aa0ba8041cbc.9d2e486a38095459 删除被会话引用模板拒绝

**模板删除（开放，带引用守卫）** · 主规格

- **WHEN** 删除被既有会话 agent_type 引用的模板
- **THEN** 拒绝并显示引用会话名单，不产生悬空引用

### S-2db4347a53ae7db8.2473184bf2d76901 general 不可删

**模板删除（开放，带引用守卫）** · 主规格

- **WHEN** 尝试删除 general
- **THEN** 可归因拒绝，general 保留

### S-da02e996118889ac.463a66626a9ea138 确认删除

**模板删除（开放，带引用守卫）** · 主规格

- **WHEN** 用户打开模板操作
- **THEN** general 隐藏删除，其他模板须按名称二次确认，取消不写入，提交时重查引用，拒绝时保留编辑内容和引用名单

### S-3d8b1aefb5a16c3a.3189ff70770e8960 本地 Codex 首启

**首启向导（空配置可启动）** · 主规格

- **WHEN** 本机安装了 Codex，配置文件缺失，用户点「使用本地 Codex」
- **THEN** 保存使用 Codex 默认模型的 general 模板，允许继续创建命名模板和会话，配置中无需添加 Provider 条目

### S-d6a09a192de950b5.4729b59c7ec103b2 空配置首启通过网关建 general

**首启向导（空配置可启动）** · 主规格

- **WHEN** 配置文件不存在时启动核心并打开 web 完成向导
- **THEN** 核心以空配置启动 serve 向导；完成后建 general（默认目录首项，用户另选时以最终选项为准）写回配置并同步运行中核心，随后可正常聊天

### S-04d16f4920568a3c.99ce9bd5771cc16f 不硬编码模型

**首启向导（空配置可启动）** · 主规格

- **WHEN** 假 probeFetch 先后返回首项不同的两份 catalog
- **THEN** 向导选用模型随 catalog 首项变化，不写死任何模型名

### S-ebf71c468b90e92e.cf56d9c3e7761f5f 探测中途失败不留半份配置

**首启向导（空配置可启动）** · 主规格

- **WHEN** 向导探测失败或用户中途放弃（未点 Start）
- **THEN** 不写盘（probeFetch 只探测），不留半份配置

### S-ce18b3cb29a72510.ef349716be3b5163 配置同步后新 provider 可解析

**管理 RPC 面同步与可归因** · 主规格

- **WHEN** web 新增 provider 并保存后建新会话
- **THEN** 组合根同步后 resolveCandidate 读到新 provider，不抛 MissingAgentProviderException

### S-a83314893d2203ef.7eaeb1d7ab904e2b 方法清单一致

**管理 RPC 面同步与可归因** · 主规格

- **WHEN** 核心启动注册管理 RPC
- **THEN** kCoreRpcMethodNames 与实现一致（漏注册抛 StateError），文档 RPC 表含全部管理方法

### S-9fa806bfdb1e5e76.dba42e4f203aa5cf 管理屏真实打开截图核对

**管理屏视觉验收** · 主规格

- **WHEN** 验收会话侧栏/provider 页/模板页/向导/占用环/全局设置菜单
- **THEN** 已有命令支持的业务操作经 CLI 发起，截图显示同根 GUI 的相应状态。检查仍包括菜单展开方向、预期控件、错误页和空窗；没有对应 CLI 入口的界面动作登记为覆盖缺口。

### S-9bb2ca20d6f01a99.c02f2f021bcc3bde 换头像后整页用户头像同步

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 用户从侧栏用户头像块选择一张图片
- **THEN** 客户端发出 `attachment.upload` 与 `profile.save`（payload 带刚拿到的路径），成功后所有用户消息气泡与侧栏头像都换成本地图片，不需要刷新页面

### S-deaae436a54cd981.ab42b3ef311e9afb 恢复默认头像

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 用户点「恢复默认」
- **THEN** `profile.save` 的 payload 头像为空串，写回的配置里不再有 `profile.avatar_path`，界面上用户头像回到身份图案

### S-27327660f3baf4e5.7417f4198fbaffbf 刷新后头像仍在

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 用户设置头像后刷新浏览器
- **THEN** `config.get` 返回同一个 `profile.avatarPath`，侧栏与气泡显示同一张图，不出现「刷新后变回默认图案」

### S-79e79919a839fdf7.4067db28595a40f7 头像资料读取失败可见

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 页面打开时 `config.get` 失败
- **THEN** 侧栏用户头像块显示「头像资料读取失败：…」与重试入口，头像按身份图案渲染，聊天屏与群视图照常加载（MUST NOT 因为这次失败挡住消息）

### S-4f0fd051e0a1bf7f.1203672936a48729 头像保存缺字段或类型错被拒

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** `profile.save` 的 `avatarPath` 被省略、传 `null`、或传数字
- **THEN** 返回 `-32602` 并点名 `avatarPath`，配置与界面头像都不变（不允许"静默当成功"）

### S-e885485ae71949da.155b9e1801284a75 头像保存失败可归因

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** `profile.save` 收到附件目录之外或已不存在的路径
- **THEN** 返回可归因错误（点名路径与附件目录），配置不变，界面显示该错误而不是静默失败

### S-0b9c8590df2dc1b2.e5d3a938091d82ef 只提交 provider 的保存不抹用户头像

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 用户已有头像，随后在 Provider 页保存一次
- **THEN** 写回后 `profile.avatar_path` 逐字不变，刷新后头像仍是那张图

### S-8885aec9928f7e5a.550189a65fd444a0 方法清单与文档同步

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 核心启动注册管理方法
- **THEN** `kCoreRpcMethodNames` 含 `profile.save` 且 `_registerMethods` 有实现（漏实现抛错），用户文档的 RPC 表里也有这一行

### S-a28e00ee2af86f6a.0679430c00185187 没有 profile 时用身份图案

**用户头像（侧栏入口与 `profile.save`）** · 主规格

- **WHEN** 配置文件里没有 `profile` 键
- **THEN** 侧栏用户头像块与用户气泡都显示由常量用户标识生成的身份图案，界面不报错、不显示空图片框

### S-8b0276669ab630cb.a6bba513ef4b8ea1 群聊下打开模板配置

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 当前会话是群聊，用户点左栏底部的「设置」再点「模板配置」
- **THEN** 宽屏 `TemplatesPage` 覆盖层打开且只盖住主区，左栏仍可见、仍可点；菜单已关闭；群视图不因打开管理页而卸载或重置

### S-fb82573d8607bde8.fd3225bb577fe081 单聊下打开 Provider 配置

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 当前会话是单聊，用户点左栏底部的「设置」再点「Provider 配置」
- **THEN** `ProvidersPage` 覆盖层打开；关闭后回到打开前的会话，标题与消息不变

### S-7f70e4964bb78fa9.3bdb519881762196 菜单恰好两项且没有别的入口

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 用户点开全局设置菜单
- **THEN** 菜单项恰好 2 项，文字逐字为「Provider 配置」「模板配置」，每项带图标；菜单里没有用户资料 / 关于 / 反馈 / 登录或任何第三项

### S-828f26a41cad3305.4841ff91ffd4da53 没有选中会话时入口仍在

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 用户删掉最后一条会话、主区是空聊天屏
- **THEN** 左栏底部「设置」按钮仍可见可用，点开仍是两项；打开 / 关闭管理页不报错

### S-9e9181035e62808f.f2de0c0d250a2056 菜单开合与键盘

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 菜单打开时按 `Escape`，或点菜单外区域；或用户连续点两次设置按钮
- **THEN** 菜单关闭（`Escape` 后焦点回到设置按钮；第二次点按钮也是关闭），页面不留下不可关闭的浮层

### S-ec34faf7d9ae7eba.6228cb6ddda19ef6 单聊与群聊切换入口不消失

**全局设置菜单（左栏底部唯一管理入口）** · 主规格

- **WHEN** 用户在单聊与群聊之间来回点选
- **THEN** 设置按钮始终在左栏底部（用户头像块上方）、位置与可用性不变，两个菜单项仍都能打开对应管理页

### S-53bcb3f1eec703cb.39ed03be34688d99 按提供方探测目录

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** 用户发起 Codex 探测或遇到探测错误
- **THEN** Codex provider 的「探测」SHALL 走 `provider-model-discovery` 的 Codex 模型发现（`model/list` RPC，失败回退 `~/.codex/models_cache.json`）：成功时把模型目录写回该 provider 并显示模型条数/档位；失败时行内显示可归因原因（不静默清空旧目录），且不阻塞模板保存/聊天发送。探测器/缓存都失败时，模板编辑器按「模板编辑器的 provider 驱动模型与档位」的降级分支处理。

### S-c6e6c333d9421af1.ea9b6ce2357a9824 新建 Codex provider

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** 用户在 Providers 页新建一个类型为 Codex 的 provider，填名称与可选 command 后保存
- **THEN** 配置的 `providers.<名>` 带 `kind: "codex"`、不含 `api_key`/`base_url`；重开编辑页仍显示 Codex 类型与 command

### S-736dba2bc386fb61.4e70518434d7253a Codex provider 探测成功

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** 用户对一个可用的 Codex provider 点「探测」，`model/list` 返回模型
- **THEN** 该 provider 的 `models` / `discovered_at` 写回，行内显示模型条数与档位；HTTP provider 的探测路径不变

### S-3c7d51e9ddd56c3d.2f41d6dc2afa2d76 Codex provider 探测失败

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** `model/list` 失败且 `~/.codex/models_cache.json` 也不可用
- **THEN** 行内显示可归因失败原因，旧目录原样保留；MUST NOT 静默清空目录、MUST NOT 让 Providers 页崩溃

### S-f78962cc68fec5e7.f5550438258d5aef HTTP provider 表单不变

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** 用户编辑一个没有 `kind` 的既有 provider
- **THEN** 表单仍显示网关地址/密钥，探测仍走既有 `GET /v1/models`，行为与本能力引入前一致

### S-2bd0953c7bb8cd9d.d67fcb78c55d6a63 编辑 Antigravity 条目

**Codex 型 Provider 的管理与探测** · 主规格

- **WHEN** 用户在桌面登记 Antigravity 并探测，随后在配对 Android 上重开
- **THEN** 显示同一主机的执行类型、命令、超时与模型探测结果，远端沿用本机命令来源限制，不能指定任意可执行文件。保存其他条目不丢失 Antigravity 字段

### S-565cfcd52f57cf81.79b69eabaf3d893b 选中 Codex provider 显示模型/档位下拉

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** 用户在模板编辑器选中一个已有 `models` 的 Codex provider
- **THEN** 模型下拉列出该 provider 的模型；选中一个模型后 effort 下拉列出其档位并预选 `defaultReasoningEffort`；工具子集勾选照常显示，模态/窗口/压缩控件隐藏

### S-7465c153ebb56823.e2eb0bb42ba1e4bc 目录为空时先探测

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** 用户选中一个 `models` 为空的 Codex provider
- **THEN** 编辑器先触发一次 `provider.probe`（有 loading 态）；成功则填充模型下拉，失败则模型自由文本 + 可见提示

### S-40c2e9a79b13c19d.31513eb708f511c0 探测与缓存都失败的自由文本降级

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** Codex provider 的模型发现两路都失败，且没有旧目录
- **THEN** 模型输入变成自由文本并显示「无法获取 Codex 模型目录」的可读提示；保存仍可用（当用户填了模型），MUST NOT 静默保存一个空模型

### S-1c48680bab469a2f.aa67d367d039e401 模板保存不带 kind

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** 用户保存任意模板
- **THEN** `template.save` 的 payload 不含模板级 `kind`；仍带 `provider`；Codex provider 下不因缺 `api_key`/`base_url` 被拒

### S-31128fe538e7ab7f.40e1f40b7ab4716c HTTP 模型只确认一次

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** 用户在模板编辑器选中一个 HTTP provider
- **THEN** 搜索期间不改当前模型。确认目录项或精确命中同一 ID 后上下文窗口与图片能力的回填一致，遇手工覆盖冲突提示复核，不显示第二个目录选择框

### S-34911fe4b2bada35.57c9983915527c94 探测晚于切换

**模板编辑器的 provider 驱动模型与档位** · 主规格

- **WHEN** 切换服务或新一轮探测完成后旧请求返回
- **THEN** 忽略旧结果，保留当前模型、手工值和错误状态。目录缺失时提供适用的手填与重试路径

### S-120ede466d69e0b2.0846588063bdc01d 两个本地选项与一个网关并存

**Antigravity 双端首启、模板和运行反馈** · 主规格

- **WHEN** 从空配置使用本地 Antigravity 创建默认模板，再添加已登记目标和网关并来回切换
- **THEN** 本地选项不要求网关或模型，已登记目标可从账号目录选择或手填，编辑与重开保持原值。未使用的目标不触发登录，Codex 默认选择和网关字段不被覆盖

### S-e7dc225e26c89e03.1e6ef59931c9994b 跨端核对同一执行

**Antigravity 双端首启、模板和运行反馈** · 主规格

- **WHEN** 用户在手机和桌面查看同一单聊、混合群及成员历史
- **THEN** 两端均能区分真实提供方、显示同一轮工具结果与最终状态，支持停止和继续。外部成员无伪造占用环，公开视图无私有参数，失败后不残留生成中状态

### S-47b13a1207e8d55a.10b39c523dbb737d 用现有模板开聊

**按屏宽创建与操作会话** · 主规格

- **WHEN** 打开草稿
- **THEN** 优先选本环境上次成功使用的有效群主模板，其次 general，再次首个可用模板。无可用项则提供新增入口，选择过期要提示改选。取消不建群

### S-7d66b6c5f18d7a57.ca23f3092bcfc1d6 添加和调整同伴

**按屏宽创建与操作会话** · 主规格

- **WHEN** 用户选人、换群主或明确重复添加同一模板
- **THEN** 同一实例只占一个位置，不自动加入原群主，按最小可用序号避开在册与草稿重名。可以单独改名，保留各自说明。确认展示人数或唯一回复者

### S-0fc3e1b48613e64b.b4ec8665ddf1fc2e 操作父子群

**按屏宽创建与操作会话** · 主规格

- **WHEN** 用户在虚拟列表展开、进入或管理一个群
- **THEN** 保留树层级和定高滚动，省略每行重复的群标。展开箭头、打开群和更多操作独立，触屏直接可达，鼠标悬停或键盘聚焦可操作。菜单绑定群 ID，回收行时关闭，删除前显示真实目标和影响

### S-a9cac28cf89c6094.e859969954f35c16 新建后返回

**从创建草稿新增模板并返回** · 主规格

- **WHEN** 保存成功或取消子编辑器
- **THEN** 成功仅刷新目录并选中新模板，取消恢复原选择，两者均恢复焦点及其他字段。不兼容的组合需就地修正，刷新失败只重读。取消建群不删除已保存模板

### S-e14cfbd36b403cf4.8378873e39597e6f 编辑未保存

**从创建草稿新增模板并返回** · 主规格

- **WHEN** 修改模板后切换、返回或请求派生
- **THEN** 继续编辑保留所有修改，明确放弃后才离开，派生不修改来源

### S-4950fb935607e192.0da25ddb7a735c78 权限与模型参数可核对

**模板分组编辑和手机保存** · 主规格

- **WHEN** 打开、修改或保存模板
- **THEN** 可见实际命令和文件权限，必带工具只读，失效工具可修正，显式空集不还原默认。模型未提供必需的窗口时才要求补填。按执行目标区分自动、可选档位和运行时默认，不支持关闭时隐藏该选项

### S-0c5555694ea223f2.afeff9e77a67e04a 调整记忆风格

**模板分组编辑和手机保存** · 主规格

- **WHEN** 选择风格、只调整当前模板或编辑共享预设
- **THEN** 局部调整复制到当前草稿，共享修改前列出影响对象并确认，跨服务提示始终可见。保留预设增删、引用守卫及不适用目标的原有边界

### S-43c93438b4d943a3.44a4de8744d96694 小屏保存

**模板分组编辑和手机保存** · 主规格

- **WHEN** 软键盘可见或校验失败
- **THEN** 保存和取消位于键盘与安全区上方，最后一项可滚入视区，错误字段获得焦点，草稿不丢失

### S-638237253c8c31c0.107361efe3922db0 管理服务

**服务配置与角色卡按需录入** · 主规格

- **WHEN** 新增或查看服务
- **THEN** 按服务类型要求必要的地址或凭证，本地服务优先自动发现。点行编辑，探测和删除收进菜单，失败行可直接重试并定位缺项。原密钥不回显，未修改不清空

### S-aa98ccafcf62ec2d.6e65d4d364b3c92c 创建角色卡

**服务配置与角色卡按需录入** · 主规格

- **WHEN** 用户录入名称和正文
- **THEN** 可采纳或改写首句摘要，标签和能力按目录选择，保留可手填的自定义标签，失效引用明确提示，重新打开不丢已有高级字段

### S-af7ac85ed85257a4.f9e3e08a9d2806e5 grace 旋钮不在两项菜单里

**通用设置面承载全局命令 grace** · 主规格

- **WHEN** 用户打开左栏底部「设置」菜单
- **THEN** 菜单仍恰好两项（Provider 配置 / 模板配置），grace 旋钮 SHALL NOT 出现在该菜单

### S-7f71f74783fac184.cc14fda88fa95c13 通用设置面可改 grace

**通用设置面承载全局命令 grace** · 主规格

- **WHEN** 用户在通用设置面修改全局 grace 并保存
- **THEN** `command.grace_ms` SHALL 更新，后续 `run_command` SHALL 用新 grace（无需重启）

### S-1e0cf38d03ff7b41.38dbc44bd784e36b config 编辑兜底

**通用设置面承载全局命令 grace** · 主规格

- **WHEN** v1 尚无 UI 旋钮，用户直接编辑 config.json 的 `command.grace_ms`
- **THEN** 核心 SHALL 读入新值生效，用户文档 SHALL 写明该键与缺省/范围

### S-1fe57e8f9a85b8c2.9d83854d9cb1024a 查看或取消

**账号和设备管理防误操作** · 主规格

- **WHEN** 进入模板、查看状态、打开退出或撤销确认后返回、取消或目标改变
- **THEN** 不触发登录、授权、退出或撤销，保留账号、配对与编辑草稿

### S-37ca703ff78d1b1a.920ffee676b7d7c0 明确提交

**账号和设备管理防误操作** · 主规格

- **WHEN** 用户在管理页明确确认仍匹配的目标
- **THEN** 同一意图最多发送一次，错误不冒充成功，结果不明确时先查状态

### S-d14fcea179b867df.847a6120ec374eb0 创建者与模板同名

**子群默认值和群设置面向实际行为** · 主规格

- **WHEN** 创建者和首位成员的默认名称相同，或者用户随后切换创建者或模板
- **THEN** 自动名采用最小可用编号，手填名不覆盖。手填冲突就地提供可用名字，保留服务端并发校验和来源边界

### S-36136bccfc430e7c.0e2f65421ae52ed4 修改群设置

**子群默认值和群设置面向实际行为** · 主规格

- **WHEN** 用户调整成员工具或群回复方式
- **THEN** 明确变更范围与权限上限，空集与继承可区分，命令和写入权限可核对。保存不扩大权限，不改变原有调度语义

### S-1c00db87d651a2e3.75583436c25e77be 候选项和模型切换

**目录选中、记忆和服务配置直接可理解** · 主规格

- **WHEN** 用户点击或用键盘选择现有目录项，或者只输入搜索词
- **THEN** 明确选择后直接应用并按现有校验允许保存，普通搜索不改配置，未知手填 ID 仍需确认。首启和模板复用已知能力，手工覆盖冲突时才复核，过期目录返回不改新选择

### S-459d3db2dd84f64d.2f77044d67236789 整理记忆与浏览服务

**目录选中、记忆和服务配置直接可理解** · 主规格

- **WHEN** 用户选记忆风格或浏览服务列表
- **THEN** 默认说明整理者、接收方、资料范围、生效时机和服务实际状态，跨服务风险保存前可见。版本、层级、原始提示、命令和超时收进详情。未探测不显示可用

### S-ef232caa6e51d8f1.34cad2b3b28d8ddc GROUP_RPC_METHODS includes all core group RPC endpoints and RpcClient honors optional timeoutMs

**Complete group RPC method registry and optional bounded RPC request timeout** · 主规格

- **WHEN** callers inspect `GROUP_RPC_METHODS` or invoke `RpcClient.request(method, params, { timeoutMs: 50 })` against an unresponsive socket
- **THEN** all core `group.*` methods are present in `GROUP_RPC_METHODS` and the timed-out request rejects cleanly after `timeoutMs` while removing its pending entry.

### S-4118e1572df5447f.f6b5327148fe68c3 Dev sidebar omits retired legacy review entry while preserving lossless history

**Retired one-time legacy maintenance entry removed from sidebar** · 主规格

- **WHEN** the desktop dev build renders the main sidebar after Stage E retirement
- **THEN** no `LegacyReview` button is shown in the sidebar footer, while member lossless history views remain fully accessible.

### S-6342949439f6b63d.6f1900cdc6893612 No providers configured shows inline guidance only after clean load

**Template editor guides users to Providers when runtime providers are absent** · 主规格

- **WHEN** the templates management view finishes loading cleanly with an empty providers list
- **THEN** the add-template button remains disabled and a concise inline hint directs the user to configure a provider in Provider settings; the hint is not shown while loading or when loading fails

### S-7983af4275a92169.57ce797373bda77c Template editor without external providers shows concise external runtime guidance

**Template editor guides users to Providers when runtime providers are absent** · 主规格

- **WHEN** the user opens the template editor and only gateway providers are available (neither configured nor locally detected Codex or Antigravity)
- **THEN** a concise inline hint inside the execution target grid cell directs the user to Provider settings for external runtimes, and the hint is hidden when a configured or locally detected Codex or Antigravity provider is present

### S-029bd463b204c3b6.c2e2a26983073447 连续两次添加同模板成员不因陈旧名单撞名

**群成员添加完成后同步最新名单再关闭弹窗** · 主规格

- **WHEN** 用户在同一群内通过「添加成员」弹窗保存第 1 名成员后立即再次打开弹窗准备添加第 2 名同模板成员
- **THEN** 第 1 次保存 SHALL 在最新成员列表同步后再关窗，第 2 次打开弹窗的默认建议名 SHALL 自动避开第 1 名成员名称且可直接保存成功

### S-5465ce5e7bf7ead5.0f70fcec924ee9c1 后台群开始工作、产出新回复并被用户查看的全链路状态变化

**左侧会话与群聊列表展示实时工作态、未读与需关注标识** · 主规格

- **WHEN** 用户停留在 A 群，B 群开始执行回复并随后完成产出新的公开消息，用户最后点击切换到 B 群
- **THEN** B 群在左侧列表先实时显示 `working` 标识，完成后切换为 `unread` 标识与提亮标题（期间不触发 B 群整群消息重拉）；用户点进 B 群后 `unread` 立即消退

### S-d46df86e8223bbdf.6a18b38e6b2e4cb8 首次升级不刷屏历史假未读且新失败与折叠子群均正确呈现

**左侧会话与群聊列表展示实时工作态、未读与需关注标识** · 主规格

- **WHEN** 已有多个历史群（含历史失败群）首次加载侧栏，随后某群发生一次未产生新公开消息的新失败，且另一折叠父群下的子群进入 `working`
- **THEN** 既有历史群初次加载全部处于 `idle`（无假未读或旧失败刷屏）；新失败群凭新 `attentionKey` 立即显示 `attention`；折叠状态的父群行立即聚合显示子群的 `working` 标识

### S-eeb5c2b81f792d73.cac5a52f93461dc8 无归档群时侧栏不变；有归档群时可展开或经 `workspace.show` 打开回看并一键恢复

**左侧会话列表提供按需展开的已归档群回看与恢复入口** · 主规格

- **WHEN** `archivedCount` 为 `0` 时渲染 `SessionList`，随后某外部调用者软归档其自建群使 `archivedCount` 变为 `1`，调用 `workspace.show { target: "group", id }` 选中该已归档群并随后点击「恢复到列表」
- **THEN** `archivedCount == 0` 时侧栏不显示「已归档」区块；归档后底部出现「已归档（1）」，通过 `workspace.show` 选中后自动展开「已归档（1）」区并呈现完整历史、归档横幅及禁用的发送入口；点击「恢复到列表」调用 `group.restore` 后该群回到主列表且可正常继续对话

### S-c566879a00864cbb.9f97a1d177f59edc 外部调用者自建群展示创建者归属且设置菜单保持两项

**左侧会话列表提供按需展开的已归档群回看与恢复入口** · 主规格

- **WHEN** 用户打开由外部调用者创建的群并检查全局设置菜单
- **THEN** 群视图可见「由 `<调用者名>`（应用外）创建」标识，且左栏底部「设置」菜单仍严格保持「Provider 配置」「模板配置」两项

### S-6ab7551085427fee.ede022450553bac3 在组合区以气泡框拼装角色卡与片段并按层预览

**提示词素材库卡片化展示与气泡框式片段组装界面** · 主规格

- **WHEN** 用户在模板或群设置中选用 1 张角色卡与 2 条提示词片段并查看分层预览
- **THEN** 组合区将角色卡与 2 条片段分别渲染为独立气泡框并支持点击展开、上移/下移与移除；预览区与成员规则来源区按 L0→L4 依次渲染虚线文件规则气泡与实线数据库片段气泡，已归档群下群共享片段与工作区规则开关均禁用。

### S-704a8dd9025a19c4.548c0d938aaa5185 在模板编辑器主表单点击生成草稿并人工审定保存

**模板编辑器与成员编辑面支持同伴协作备注与人工确认草稿** · 主规格

- **WHEN** 用户在模板编辑器打开已有协作历史的模板并点击主表单区的「基于协作记录生成草稿」
- **THEN** 界面调用 `template.peerNotes.draft`，将返回的草稿填入同伴协作备注输入框并标为未保存改动（不自动触发 `template.save`）；用户修改后点击保存才将最终内容写回模板

### S-8ac3149ff21beefd.e7421654ca487bd9 新建与派生模板同伴备注默认为空且可清空已有备注

**模板编辑器与成员编辑面支持同伴协作备注与人工确认草稿** · 主规格

- **WHEN** 用户打开新建模板表单、从含 `peer_notes` 的已有模板点击「派生」、或清空已有模板的同伴协作备注并保存
- **THEN** 新建表单与派生表单的同伴协作备注输入框均默认为空；清空已有模板并保存时向 `template.save` 发送空串以移除配置中的 `peer_notes`

### S-3e04ed81d6a55d87.029c230c44e5a9e0 一键复制外部 Agent 使用提示词

**桌面端提供一键复制外部 Agent 提示词与统一反馈面板** · add-external-agent-prompt-and-feedback (ADDED)

- **WHEN** 用户在桌面端侧栏页脚点击「复制 Agent 提示词」
- **THEN** 前端请求 `external.guide`，将返回的最新提示词写入剪贴板并在按钮上显示短暂「已复制」反馈；不打开额外弹窗，不中断当前聊天会话

### S-7c38f62d3731e2a4.83339aa0dadbf0c2 通过反馈面板提交 GitHub Issue 或降级为网页预填

**桌面端提供一键复制外部 Agent 提示词与统一反馈面板** · add-external-agent-prompt-and-feedback (ADDED)

- **WHEN** 用户打开「反馈问题」面板填写标题和描述并勾选「附带脱敏环境信息」
- **THEN** 预览区可见完整脱敏 Markdown（仅含版本/系统/环境元数据，不含聊天正文与 Token）；已配置 Token 时点击提交调用 `feedback.submit` 并展示返回的 GitHub Issue 编号与链接；未配置 Token 时可直接点击打开预填好的 GitHub Issue 网页链接或复制 Markdown

### S-115bab68882d2623.c728ef5783204659 远程移动端与全局设置菜单边界保持不变

**桌面端提供一键复制外部 Agent 提示词与统一反馈面板** · add-external-agent-prompt-and-feedback (ADDED)

- **WHEN** 页面处于 `remoteMobile` 模式或打开「设置」菜单
- **THEN** 远程移动端不显示本机「复制 Agent 提示词」与「反馈问题」入口；桌面端 `GlobalSettingsMenu` 仍保持恰好两项（「Provider 配置」「模板配置」）
