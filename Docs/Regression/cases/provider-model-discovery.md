# provider-model-discovery

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-411270796bc0a1db.ddc6e10e6f76fa6f 添加第二个 Provider

**Provider 管理页支持增删改与改名** · 主规格

- **WHEN** 用户在 Providers 页填写新名称、网关地址与密钥并保存
- **THEN** 配置 `providers` 出现第二个键，既有 Provider 与其它配置段原样保留，模板编辑器的 provider 下拉同时列出两条

### S-defbd4fc2c33ca29.56ea7887674a22e0 改名级联引用模板

**Provider 管理页支持增删改与改名** · 主规格

- **WHEN** 用户把被两个模板引用的 Provider 改名并保存
- **THEN** 配置中旧键消失、新键携带原值，且这两个模板的 `provider` 字段同时变为新名，重新加载后无悬空引用

### S-c2b548906cb81c1e.f7d993bc2c9e1911 被引用时删除被拒

**Provider 管理页支持增删改与改名** · 主规格

- **WHEN** 用户尝试删除一个仍被某模板引用的 Provider
- **THEN** 删除被拒绝，该行显示引用它的模板名列表，配置不变

### S-3c308ace2acbefa0.4c56ac6bbf18fcce 仅用于生图的 Provider 改名或删除

**Provider 管理页支持增删改与改名** · 主规格

- **WHEN** 用户改名一个仅由全局生图设置和模板生图覆盖引用的 Provider
- **THEN** 两处引用同步更新，上游模型 ID 原样保留；删除该 Provider 时能看到两处占用

### S-05de153bbc090378.7519d6f55f8d0201 改名后旧名称被另一网关复用

**Provider 管理页支持增删改与改名** · 主规格

- **WHEN** 活跃实例固定的 Provider A 改名为 B，随后另建一个名为 A 的 Provider
- **THEN** 该实例下次请求使用 B 所代表的原 Provider；重启恢复后仍如此。若原 Provider 已被合法删除，残存快照报告目标失效，不会将请求发给同名新网关

### S-b3a7cdfbefe4ad66.8180ea32e380e606 用户粘贴带 /v1 的网址

**网关地址存储前归一化** · 主规格

- **WHEN** 用户输入 `http://127.0.0.1:3425/v1` 并保存
- **THEN** 存储值为 `http://127.0.0.1:3425`，对话与探测 URL 分别拼成 `/v1/messages` 与 `/v1/models`，不出现 `/v1/v1/`

### S-cdf01c62b72ed8a4.777cf7736ba353df 带子路径的地址不受影响

**网关地址存储前归一化** · 主规格

- **WHEN** 用户输入 `https://api.deepseek.com/anthropic` 并保存
- **THEN** 存储值逐字保留（尾部不是 `/v1`），两条拼接仍与现状一致

### S-9217cbd840e90eec.ae351ad10eda0efa 手动探测成功

**模型探测请求形态** · 主规格

- **WHEN** 用户对一个可达的 magpie 标准网关点击"探测"
- **THEN** 界面显示本次结果的"新增 N，更新 M，移除 K，丢弃 X"计数，目录与 `discovered_at` 写入配置

### S-ab7e085c7be4cd60.018573289ebcdedf 保存 Provider 后自动探测一次

**模型探测请求形态** · 主规格

- **WHEN** 用户保存一个新 Provider 且其网关可达
- **THEN** 保存成功后自动完成一次探测，目录状态显示在列表行内

### S-5b2266a558589e47.a09650d33dd81173 启动不产生网络请求

**模型探测请求形态** · 主规格

- **WHEN** 应用带着含两个 Provider 的既有配置冷启动
- **THEN** 启动过程不发生任何模型探测请求（既有对话恢复行为不受影响）

### S-ffd0e3be6d36d168.502baa41d4ab7ddc 实测网关目录落库

**目录解析按 magpie 事实标准逐字段回落** · 主规格

- **WHEN** 对本机 magpie 网关探测成功（2026-11-04 实测其目录含 10 条、3 个上游）
- **THEN** 每个条目的 `id`、`display_name`、`context_window`（如 `deepseek/deepseek-flash` 为 1048576）、`modalities.input`（含 `video` 的照录）、`supported_reasoning_levels` 全部写入 `providers.<名>.models`

### S-3caec45d8c194529.36aedec2e84e3379 坏条目不砸整份目录

**目录解析按 magpie 事实标准逐字段回落** · 主规格

- **WHEN** 响应 `data` 数组里有一条缺 `id`
- **THEN** 其余条目全部正常入库，日志有一行点名被丢弃条目的原始 JSON

### S-b5f46561dbb45823.3c8aec43a8275066 非标准响应整体作废

**目录解析按 magpie 事实标准逐字段回落** · 主规格

- **WHEN** 端点返回顶层数组或非 JSON 文本
- **THEN** 判定不是 magpie 标准目录，旧目录与 `discovered_at` 不变，界面显示总字符数、按 `spill.preview_chars` 长度的预览、"已略去多少字符"与完整响应落盘文件的路径

### S-540ca06d564a4ea9.cc78ec204068ed24 截断后全文仍可取回

**目录解析按 magpie 事实标准逐字段回落** · 主规格

- **WHEN** 原始响应超过预览长度且用户在界面看到截断标记
- **THEN** 按界面给出的 `~/.aliasagent/logs/model_discovery_error_<UTC 时刻>.txt` 路径能读到与网关返回逐字节相同的完整响应

### S-208c2f3f928966e7.fa0b9bc2eb94b3fa 目录与模板能力分别处理

**目录解析按 magpie 事实标准逐字段回落** · 主规格

- **WHEN** 两家 Provider 有同名模型，一家声明 video，另一家没有输入信息
- **THEN** 只有前者提供原生视频候选，后者显示未知。回填与保存模板不向旧 input_modalities 写入 video，不抹掉目录的原始声明

### S-9130362b8511014c.6c3dcccf64664a17 模型从网关消失

**目录持久化与整配置写回** · 主规格

- **WHEN** 网关目录里原有、本地目录里也有的某模型在本次探测不再返回
- **THEN** 新目录不含该模型，界面结果计数"移除 1"，已保存模板的字段不被回改

### S-c15d97ab75a13489.02ab9159fbdf67c5 旧配置直接可读

**目录持久化与整配置写回** · 主规格

- **WHEN** 加载一份没有任何 `models`/`discovered_at` 键的既有配置
- **THEN** 每个 Provider 解析为空目录 + 从未探测，列表显示"未探测"，全部既有功能不回归

### S-996e2361fc0e9d0d.eafee393fc11a776 网关未启动

**探测失败可见且不破坏旧目录** · 主规格

- **WHEN** 用户对网关进程未启动的 Provider 点探测
- **THEN** 行内显示连接失败原因，旧目录仍可被模板编辑器用作下拉来源

### S-7552bf109c4c76f6.ea2ebe5a6a1d38a4 密钥错误 401

**探测失败可见且不破坏旧目录** · 主规格

- **WHEN** 网关对探测返回 401
- **THEN** 界面显示"探测失败：HTTP 401"，日志与界面均不含密钥明文

### S-a6f3f5554e93ae56.6faab142ad16ba5f 无 native_endpoints 的模型仍可选

**native_endpoints 与 pricing 仅展示不门禁** · 主规格

- **WHEN** 用户选中一个目录条目不含 `native_endpoints` 的模型
- **THEN** 正常回填与保存，无警告弹窗；若同 Provider 的其它条目带该字段，其值仅显示为说明文字

### S-d3b3ae376b390439.b7bf3c9c10f20915 model/list 分页并写回目录

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** 一个 Codex provider 的 app-server 第一页返回 2 个模型 + `nextCursor`，第二页返回 1 个模型且无 `nextCursor`
- **THEN** 该 provider 的 `models` 有 3 条映射后的条目（含 `display_name` / 输入模态 / 档位 / 默认档），`discovered_at` 更新；短生命周期进程在查询后关闭；MUST NOT 发 `GET /v1/models`

### S-abb19d17c59fc827.a9ef6eb2a2a505a4 models_cache 回退

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** `model/list` 因无网络/未登录失败，但 `<当前数据根>/codex/models_cache.json` 存在且形状合法
- **THEN** 目录按缓存映射写回，状态/日志标明来源为缓存；模板编辑器能显示缓存里的模型与档位

### S-ff60730ce19b17de.b7660e045b78d88c 两路都失败保留旧目录

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** `model/list` 失败且 `models_cache.json` 不存在或无法解析
- **THEN** 旧 `models` / `discovered_at` 原样保留，返回可归因错误；MUST NOT 清空目录、MUST NOT 静默返回空下拉

### S-647a67f913ce0e05.8a776a52fc7b0bbd 档位按模型给出且不套五档白名单

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** 选中一个 `supportedReasoningEfforts` 为 `low`/`medium`/`high`/`xhigh`/`max`/`ultra` 的 Codex 模型
- **THEN** effort 下拉列出该六档并预选 `defaultReasoningEffort`；`ultra` 不被本产品五档白名单过滤掉

### S-c33616057b578189.bcb8b035818d6e5f 模板编辑器消费目录

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** 用户在模板编辑器选中一个已有目录的 Codex provider
- **THEN** 模型下拉来自该 provider 的 `models`；选中模型后 effort 下拉来自该条目的档位，缺省为 `defaultReasoningEffort`；运行时投递经 `turn/start.effort`

### S-461d13217a6bdd84.d2dcb44501079fc9 HTTP provider 的探测路径不变

**Codex 型 Provider 的模型与档位发现** · 主规格

- **WHEN** 用户对一个 HTTP provider 点「探测」
- **THEN** 仍走既有 `GET {base_url}/v1/models` 与既有目录解析；本要求只覆盖 `kind: "codex"` 的 provider

### S-cdf332b3cd42acc0.fa2ab81453cfde22 默认目录没有列出生图模型

**生图目录独立发现与报告** · 主规格

- **WHEN** 默认目录只有对话模型，带参数目录返回含斜杠的 ID 且条目标注 `kind=image`
- **THEN** 生图选择器列出完整 ID，聊天选择器保持原有目录，全程不调用生成端点

### S-16561d0d5285acde.f5a1084972e0004f 网关忽略查询参数

**生图目录独立发现与报告** · 主规格

- **WHEN** 带参数查询仅返回同一批聊天模型，其中一个支持图片输入，全部缺少图片生成标记
- **THEN** 界面报告无法确认图片生成能力，不把这些模型加入自动发现的生图候选

### S-44038ab8e8f8f7dc.36476f88d01e8514 权威空结果与失败有不同含义

**生图目录独立发现与报告** · 主规格

- **WHEN** 已确认支持分类查询的网关成功返回空图片列表
- **THEN** 显示已发现 0 个模型并更新该目录；超时、异常响应或无法确认分类时则显示对应状态，保留旧目录和上次成功时间

### S-fe2491f1785d0333.27e3c136dca9dddd 两个目录独立完成

**生图目录独立发现与报告** · 主规格

- **WHEN** 一项目录刷新成功而另一项失败
- **THEN** 成功项及时更新，失败项保留上次可用结果；同一 Provider 的较晚探测不会被早先请求的迟到响应覆盖

### S-11da271b638e6f5d.99ed04f470bff813 首次探测为空

**生图目录独立发现与报告** · 主规格

- **WHEN** 当前 Provider 地址与凭据尚无分类查询证据，第一次带参数的查询返回空数组
- **THEN** 显示“未能确认”，不记录成功的分类能力；用户仍可手填已知模型

### S-795e1dd7d023bc5c.417f3d7c7c01f56b 更换地址或凭据后收到空结果及迟到响应

**生图目录独立发现与报告** · 主规格

- **WHEN** 已验证的 Provider 更换归一化地址或凭据，新查询返回空数组，旧查询的成功响应随后到达
- **THEN** 新配置显示“未能确认”，不把旧目录用作当前候选，也不沿用旧的证据或成功时间。旧响应被丢弃；仅改显示名则保留同一配置的证据

### S-2603f472ad2f8080.dd9e0d157d095550 查询参数被忽略但原始目录含生图条目

**生图目录独立发现与报告** · 主规格

- **WHEN** 两个请求返回相同的混合列表，其中某条有明确图片生成标记
- **THEN** 可列出该模型，但不记录网关已支持分类查询；后续空响应仍不足以判定为 0

### S-ba97b7ef1d99aee2.4929484193b99ac2 按当前模型更换档位

**Antigravity 使用账号实际模型与思考档位** · 主规格

- **WHEN** 用户选择另一模型，CLI 更新其可选档位和默认值
- **THEN** 展示和实际执行使用新模型的有效值，没有档位时省略覆盖，不套用 HTTP 或 Codex 的枚举，显式选择无法生效时指出原值及原因

### S-e51e6635ec400ef6.b46cde1eabef97be 探测失败或返回顺序颠倒

**Antigravity 使用账号实际模型与思考档位** · 主规格

- **WHEN** 两个目标先后探测，前者迟到，后者离线、未登录或目录为空
- **THEN** 结果按目标和当前请求归属更新，不覆盖其他目标、旧有效目录和用户输入。说明恢复办法，仍可手填已登记模型或使用本地默认值，允许保存和发起独立执行

### S-7e5104e3b88aec58.3072b4d551d2dbd4 本地与已登记的目录范围

**Antigravity 使用账号实际模型与思考档位** · 主规格

- **WHEN** 本地探测成功，随后同名登记目标切换命令或类型
- **THEN** 本地探测不写用户 Provider，已登记目录仅随匹配的目标和来源保存，来源变化后不把旧目录当成新来源的探测结果

### S-a41abd4afb71d4ea.be52d278ea46c571 仅有输出或视频声明

**独立解析音频输入声明** · 主规格

- **WHEN** 只有 audio 输出、只有视频输入、字段缺失或目录支持但路由不能传音频
- **THEN** 不得根据模型名、输出或视频推定可发送音频。保留原始声明和实际不可用原因，不影响其他模态
