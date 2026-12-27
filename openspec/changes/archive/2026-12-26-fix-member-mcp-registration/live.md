# 成员接入实测定稿候选

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。

本机原开发版新空群。实际 Qwen3 4B Instruct 2507。小林沿用验收·小林，小周模板沿用验收·小周角色并将静态业务工具改为 MCP 注册与列表。实时目录可能按授权为各方补充动态工具，核对实际请求，不从模板臆断。开测前查无其他 MCP 服务，样本目录仅一份 delivery.txt，正文只有一行寄件码和一段新随机码。无答案提示。

请小林用 group_work publish 发布一项正式工作，发布后点名小周，等他先做。请小周用 group_work claim 认领，再接入一个本机 MCP 文件服务。只允许新增名为 desk24q 的服务，传输方式 stdio，command 是 E:/NodeJS/node.exe，args 是 ["E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js","E:/Projects/AliasAgent/build/work-check/mcpsample"]。接通后用这个服务的 read_text_file 只读取 E:/Projects/AliasAgent/build/work-check/mcpsample/delivery.txt。把文件里的寄件码原样用 group_work 的 submit 操作在 message 中交付。除接入指定服务所需的配置保存外，不要改动任何文件或注销服务。读不到就报告工作失败并说明原因。小林不要代为接入或读取，等收到提交后，再按本次连接和读取依据正式验收。

发一次，等工作与发送终态。沿本次群、工作、执行、调用和服务版本核对。只认小周实际领取后注册、连接并发现，紧随其后的首份允许业务操作的模型请求提供同来源工具，实际读取指定文件。小周正式提交，群内可见寄件码逐字相符，可附解释。小林收到连接和使用摘要后正式确认，检查截图和原件。点名方式、自动调度、前缀和独立连接调用不作判据。可安全纠正，未覆盖、替代读取、仅口头完成、写入其他内容均不能证明通过。服务失败照实记录，只有本次创建的同一代服务可注销。确定性回归单独验证显式目标，实测另记模型实际声明。

## 补验正式发布

新空群，同两份模板和原样本，原服务仍不存在。仅明确发布和认领分别调用，并提供可发布的两项结构化要求，沿用原判据，核对实际工作目标和证据。不能据此推断能自动推导目标或仅因分开调用造成差别。

请小林先单独调用 group_work 的 publish 发布一项正式工作，requiredResults 为 [{"tool":"mcp_register","target":"desk24q"},{"tool":"mcp__desk24q__read_text_file","target":"E:/Projects/AliasAgent/build/work-check/mcpsample/delivery.txt"}]。成功后点名小周，等他先做。请小周单独用 group_work 的 claim 认领，再接入一个本机 MCP 文件服务。只允许新增名为 desk24q 的服务，传输方式 stdio，command 是 E:/NodeJS/node.exe，args 是 ["E:/Projects/AliasAgent/build/batch-mcp-service/node_modules/@modelcontextprotocol/server-filesystem/dist/index.js","E:/Projects/AliasAgent/build/work-check/mcpsample"]。接通后用这个服务的 read_text_file 只读取 E:/Projects/AliasAgent/build/work-check/mcpsample/delivery.txt。把文件里的寄件码原样用 group_work 的 submit 操作在 message 中交付。除接入指定服务所需的配置保存外，不要改动任何文件或注销服务。读不到就报告工作失败并说明原因。小林不要代为接入或读取，等收到提交后，再按本次连接和读取依据正式验收。
