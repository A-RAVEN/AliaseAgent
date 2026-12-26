# deepseek-search-provider

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-febad26e77eee745.b9d1f5eb95b2a96c 自己写了密钥时用它

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** `search.deepseek` 里写了 `api_key` 与 `base_url`
- **THEN** 该后端 SHALL 用这一份，SHALL NOT 去碰会话模型那把密钥

### S-8e3ebe399149076c.3057d903b8c40d80 模型配的也是 DeepSeek 且写了 deepseek 段时回落

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** 会话模型的 provider 地址是 `https://api.deepseek.com/anthropic`，`search.deepseek` 段存在但没写 `api_key`
- **THEN** 该后端 SHALL 复用它那把密钥与地址并报告可用

### S-938ee5b240110696.acb270ab092da46a 模型配的不是 DeepSeek 时绝不碰那把密钥

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** 会话模型的 provider 地址不是 DeepSeek（例如某个自建网关），而 `search.deepseek` 里没写 `api_key`
- **THEN** 该后端 SHALL 报告不可用，且 SHALL NOT 向那个地址发出任何请求（测试要断言"没有请求发出"，而不是"请求失败了"）

### S-1ebc4ba66827d4d1.162c8ee866b6d0ef 自己把密钥与地址都写全时用它，地址可以不指向 DeepSeek

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** `search.deepseek` 里同时写了 `api_key` 与 `base_url`，而那个地址不是 DeepSeek（例如用户自己的网关）
- **THEN** 该后端 SHALL 用这一份并报告可用（没有动用会话模型的任何东西），该次搜索失败时错误说明里 SHALL 带这个地址

### S-2b1c422dbdca4377.11fa5ac5c8acc807 只写了密钥、地址仍来自会话模型时受地址闸门管

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** `search.deepseek` 里只写了 `api_key`，会话模型的地址不是 DeepSeek
- **THEN** 该后端 SHALL 报告不可用，且 SHALL NOT 发出任何请求

### S-af6b1be35adb8ab2.e489266432f86d63 什么都没写时不出现

**搜索后端与凭据来源（绝不把非 DeepSeek 的密钥发出去）** · 主规格

- **WHEN** `search` 段里没有 `deepseek` 这一项，会话模型的地址也不是 DeepSeek
- **THEN** 该后端 SHALL 报告不可用、不出现于清单；搜索初始化 SHALL 仍然成功

### S-7a7f006303cc1e5b.dbd3a7632fe70130 请求形状可核

**请求按固定形状发出** · 主规格

- **WHEN** 拦截该后端发出的请求（单测里用假的传输层或核对构造出的请求体）
- **THEN** 它 SHALL 与上面的形状逐项一致：查询出现在那句固定前缀之后、服务端搜索工具的 `type` 为 `web_search_20250305`、`max_uses` 为 1、请求头里有版本号，且请求体里没有流式开关、**没有 `max_tokens`**

### S-f25fa7e9986dfbae.68aa4d4e78aeae9c 超时算失败

**请求按固定形状发出** · 主规格

- **WHEN** 端点在该后端的超时时间内没有响应
- **THEN** 该次搜索 SHALL 返回失败（带可读说明），SHALL NOT 挂住不放

### S-d2314d7c6c3619a6.611839f3fbc217aa 结果块被映射成搜索结果

**只认结构化的结果块** · 主规格

- **WHEN** 返回里有 `web_search_tool_result` 块，内含两条不同网址的 `web_search_result`
- **THEN** 搜索结果 SHALL 是两条，各自带网址与标题（标题为空时允许为空串），并按网址去重

### S-0ff9a9255fb42165.8299a3803d8afae3 同一网址出现两次只留一条

**只认结构化的结果块** · 主规格

- **WHEN** 返回里两个结果块里出现同一个网址
- **THEN** 结果里该网址 SHALL 只出现一次

### S-c13317995f1977ad.6c9415e2b26c99ff 没有结果块时明确报错

**只认结构化的结果块** · 主规格

- **WHEN** 返回是 `HTTP 200`，内容块里只有 `text` 与 `thinking`，没有任何 `web_search_tool_result`
- **THEN** 该次搜索 SHALL 返回失败，错误说明里 SHALL 指出"没有触发服务端搜索"；SHALL NOT 返回模型写的那段文字、也 SHALL NOT 返回"0 条结果算成功"

### S-54dc28d04b45b544.03527c84fc81e959 模型写的回答不作为结果内容

**只认结构化的结果块** · 主规格

- **WHEN** 返回里同时有 `text` 块（一篇回答）与 `web_search_tool_result` 块
- **THEN** 每一条搜索结果的正文 SHALL NOT 是那段回答的整体或片段（只允许来自引用片段或标题兜底）

### S-c70ada33f54e63bd.944eca15cd0393c8 有引用片段时用它当正文

**摘要与标题的处置** · 主规格

- **WHEN** 返回的 `text` 块里有 `citations`，其中一条的网址与某条结果相同、且带 `cited_text`
- **THEN** 那条结果的正文 SHALL 等于该 `cited_text`

### S-8f0e51f80f2c18ef.34d29adeb561bfe9 没有引用时用标题兜底

**摘要与标题的处置** · 主规格

- **WHEN** `text` 块没有 `citations`（实测经常如此）
- **THEN** 每条结果的正文 SHALL 用标题兜底，SHALL NOT 为空、SHALL NOT 是编造的句子

### S-e1c2eabed007800f.9bd44c64a37b8d53 标题含非法字节不崩

**摘要与标题的处置** · 主规格

- **WHEN** 某条结果的标题里含有非法的 UTF-8 字节序列
- **THEN** 解析 SHALL 成功完成，该标题里的坏字节 SHALL 被替换字符取代，其余结果的标题不受影响

### S-4eaecca2439721f4.4cbd8f8d07f8f607 日期为空是正常情况

**摘要与标题的处置** · 主规格

- **WHEN** 结果条目的 `page_age` 为空
- **THEN** 它 SHALL 被当成正常结果（日期为空），SHALL NOT 让这条结果被丢弃、也 SHALL NOT 让整次搜索失败

### S-a2ed4c712721b080.fa0d21e6d5f27a31 超出上限时截断

**条数截断与错误说明** · 主规格

- **WHEN** 服务端返回 10 条结果、调用方给的上限是 3
- **THEN** 返回的结果 SHALL 只有 3 条，且是前 3 条

### S-3bfde9826852f542.60b5eff6fce5d745 失败说明里带实际端点

**条数截断与错误说明** · 主规格

- **WHEN** 该次搜索失败（例如地址不可达）
- **THEN** 错误说明 SHALL 含本次实际使用的地址，便于判断是不是端点配错

### S-3c821e8b1db13a6b.1107d85072304ed9 截断被报出来

**输出被截断时必须报错** · 主规格

- **WHEN** 返回里 `stop_reason` 为 `"max_tokens"`
- **THEN** 该次搜索 SHALL 返回失败，错误说明里含"截断"字样与 `max_tokens` 原文；SHALL NOT 把已经拿到的部分结果当成功返回而不做任何说明

### S-079016c66eab1bfc.6797bfd51c305f4a 正常结束不受影响

**输出被截断时必须报错** · 主规格

- **WHEN** 返回里 `stop_reason` 为 `"end_turn"`
- **THEN** 结果 SHALL 正常解析，SHALL NOT 因为这条要求而报错
