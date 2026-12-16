## MODIFIED Requirements

### Requirement: Codex 型 Provider 的模型与档位发现

本条 SHALL 覆盖既有「Provider 管理页支持增删改与改名」「模型探测请求形态」「目录解析按 magpie 事实标准逐字段回落」「目录持久化与整配置写回」对 **Codex provider** 的适用范围：Codex provider 没有网关地址/密钥，管理页显示 `command` / 超时；探测走本条的 `model/list` / `models_cache.json`，而不是 `GET /v1/models`；目录仍写 `providers.<名>.models` / `discovered_at`。HTTP provider 的既有四条要求逐字不变。

`kind: "codex"` 的 provider SHALL 使用与 HTTP provider 不同的模型发现路径：**不得**向 `base_url` 发 `GET /v1/models`（Codex provider 没有 `base_url`）。发现 SHALL 按以下优先级进行：

1. **`model/list` RPC**：为该 provider 的 `command` 起一个**短生命周期** app-server 连接，完成 `initialize` / `initialized` 后调用 `model/list`——参数为 `ModelListParams` 的 `cursor` / `limit` / `modelProvider` / `includeHidden`，响应为 `ModelListResponse` 的 `data` / `nextCursor`；SHALL 按 `nextCursor` 取完（不设自造上限），随后关闭该短生命周期进程。每个 `Model` SHALL 映射到既有 `ModelCatalogEntry`：`id` → `id`、`displayName` → `display_name`、`inputModalities` → `modalities.input`、`supportedReasoningEfforts` → `supported_reasoning_levels[].effort`、`defaultReasoningEffort` → `default_reasoning_effort`（`ModelCatalogEntry` 的新增可选字段）。映射结果 SHALL 写回 `providers.<名>.models` 并更新 `providers.<名>.discovered_at`（UTC ISO 8601）。
2. **`<当前数据根>/codex/models_cache.json` 回退**：RPC 不可用（无网络、未登录、版本不支持、连接失败）时，SHALL 解析该文件：顶层 `{fetched_at, etag, client_version, identity, models}`，`models` 每项 `{slug, display_name, description, default_reasoning_level, supported_reasoning_levels:[{effort, description}...]}`；按 `slug` → `id`、`display_name` → `display_name`、`default_reasoning_level` → `default_reasoning_effort`、`supported_reasoning_levels[].effort` → `supported_reasoning_levels` 的同一形状映射，并写回同一对 provider 字段（`discovered_at` 用回退发生时刻或缓存 `fetched_at`，MUST 在状态里标明来源是缓存）。
3. **两者都失败**：SHALL 保留该 provider 的旧目录与 `discovered_at` 不变，返回可归因错误（点名 provider、RPC 失败原因、缓存路径/解析失败原因）；MUST NOT 静默清空目录、MUST NOT 编造模型。

模板编辑器 SHALL 从该 provider 的 `models` 取模型下拉；选中模型后的 effort 下拉 SHALL 取该条目的 `supportedReasoningEfforts`，缺省预选 `defaultReasoningEffort`；运行时该档位经 `turn/start.effort` 投递。本能力 MUST NOT 再用本产品的五档白名单过滤/映射 Codex 档位（`low`/`medium`/`high`/`xhigh`/`max` 只是可能出现的子集，`ultra` 等 Codex 档位照常显示与保存）。`provider.probe` 对 Codex provider SHALL 走本要求；`provider.probeFetch`（首启向导）仍只服务 HTTP provider。

#### Scenario: model/list 分页并写回目录

- **WHEN** 一个 Codex provider 的 app-server 第一页返回 2 个模型 + `nextCursor`，第二页返回 1 个模型且无 `nextCursor`
- **THEN** 该 provider 的 `models` 有 3 条映射后的条目（含 `display_name` / 输入模态 / 档位 / 默认档），`discovered_at` 更新；短生命周期进程在查询后关闭；MUST NOT 发 `GET /v1/models`

#### Scenario: models_cache 回退

- **WHEN** `model/list` 因无网络/未登录失败，但 `<当前数据根>/codex/models_cache.json` 存在且形状合法
- **THEN** 目录按缓存映射写回，状态/日志标明来源为缓存；模板编辑器能显示缓存里的模型与档位

#### Scenario: 两路都失败保留旧目录

- **WHEN** `model/list` 失败且 `models_cache.json` 不存在或无法解析
- **THEN** 旧 `models` / `discovered_at` 原样保留，返回可归因错误；MUST NOT 清空目录、MUST NOT 静默返回空下拉

#### Scenario: 档位按模型给出且不套五档白名单

- **WHEN** 选中一个 `supportedReasoningEfforts` 为 `low`/`medium`/`high`/`xhigh`/`max`/`ultra` 的 Codex 模型
- **THEN** effort 下拉列出该六档并预选 `defaultReasoningEffort`；`ultra` 不被本产品五档白名单过滤掉

#### Scenario: 模板编辑器消费目录

- **WHEN** 用户在模板编辑器选中一个已有目录的 Codex provider
- **THEN** 模型下拉来自该 provider 的 `models`；选中模型后 effort 下拉来自该条目的档位，缺省为 `defaultReasoningEffort`；运行时投递经 `turn/start.effort`

#### Scenario: HTTP provider 的探测路径不变

- **WHEN** 用户对一个 HTTP provider 点「探测」
- **THEN** 仍走既有 `GET {base_url}/v1/models` 与既有目录解析；本要求只覆盖 `kind: "codex"` 的 provider
