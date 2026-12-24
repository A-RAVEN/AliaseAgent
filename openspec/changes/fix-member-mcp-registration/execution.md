# 执行记录

36316c9 后由 mcp_pre_review 独立前审，修正规格引用、服务代次、未声明目标边界、恢复及授权要求，见设计末节。stdio_blind 和 stdio_judge 指出不要写文件和配置保存冲突，成员可能看到动态目录，点名及寄件码格式不能过严。修订实际题面和判据，按真实加载的工具核对。

mcp_pre_review 复核通过。stdio_blind 和 stdio_judge 复核通过题面，开测须另核对实际工具范围、策略和上传证据。清理仅限执行方。

## 回归与实测准备

b-first.log 发现旧断言没区分保存后失败，以及过滤单字母键误伤普通报错。按实际返回修正类型并按独立字段过滤键。b2 用现有 axum 字节接口实现本地 HTTP 服务，不新增库。b3.log 中 28 通过，5 项默认隔离。b3-isolated.log 发现同一夹具重用 submit 调用 ID，及进程级管理器关闭后不能继续跑别的用例。修正调用标识，按测试声明独立进程运行，b4-mcp_* 四项通过，另有 b3-isolated 的 mcp_file_service 通过。覆盖真实文件服务的显式双目标、无名失败后纠正、只注册拒绝、换代后拒绝、禁用保存及空目录协议回归。HTTP 只用本地受控服务验证传输与发现。

本机 v7，群 31f2a341-a9dd-444c-a650-9b9a761abfc4「验收 · 成员接入文件服务」。开始前无其他服务，群主沿用验收·小林，模板还有缺省时钟和音频分析，不能接入或用内置文件读取。执行者验收·接入小周经 template.save 原名更新关闭缺省音频业务工具，限定 mcp_register / mcp_list，无动态豁免。见 before、restricted、policy。delivery.txt 寄件码只保留在样本文件，哈希见 build/work-check/delivery-before.json。用户题面允许配置保存，不提供寄件码。

1898 发送的 1899 publish 和 group_send 被混合批次校验共同拒绝。小周只提议三次，无认领、注册或读取。群聊出现错误码 D987654321 及群主口头通过。三个提议全部 rejected，无正式完成记录，mcp.status 仍为空，样本哈希未变。group.task.get 只证明发送处理完成。另测正式发布路径，保留原失败，不作为成功。public_name 保留本例完整名，b4-mcp_authorized_member.log 已实际预声明同形动态工具成功。

v7b 276cd52d-3814-4e79-9974-ff21eba34906 发送 1916。双目标发布、认领均成功。一次 mcp_register_stdio 缺 args（desk-context1 中 fields 与 child.json 对照），只启动 Node，探针和初始化都超时。正式工作失败，未读取。成员和群主猜测路径或权限错误没有依据。按同代 de241e1b-d3cf-4e0a-a07a-3a5e337733db 注销，样本哈希不变。两位审题人复核通过，v7 和 v7b 样本答案未外泄。下一版新空群同题复测一次。
mcp_pre_review 范围复核通过。新 stdio 模型 schema 显式要求参数列表，启动裸 Node 时无脚本或选项提前拒绝。保留预载、独立程序、禁用和原接口。另修订与脱敏要求冲突的旧日志条款，按行记录 stderr 安全标记，不让第三方伪造宿主告警。

新入口缺参检查使用 v7b 实际已知字段集合和空数组分别回归，拒绝在写入前发生。模型收到真实拒绝才算自然纠错。模板保留原逻辑权限，不向用户多加一个开关。

## v8 原题实测

群 0ac1550c-e1bc-4668-9c9d-8b0eec948f1f「验收 · 文件服务启动参数」，发送 1930。原件位于 build/work-check/v8。desk-history 与 desk-task 中 1931 发布两项要求，小周一次额外提议 1934 在 1946 自动驳回，1936 认领的是群主发布项。1938 注册实际带 args 字符串数组，子进程 7980 的脚本和参数与原件相符（child.json）。status-8a 显示 14 个工具。desk-usage1.json 中 467da939 请求只提供三项管理工具，随后 580b1124 的上传目录含同代 read_text_file。1939 读取、1940 提交、1941 公开寄件码 bc82396e6d91 与原件相符。desk-usage0 的 workReviews 表明小林收到同一版本的连接和服务文件读取依据。1943 正式确认成功，1945 再次转述，见 desk.png。服务代次 ef3cf85a-0e85-40db-9f3b-e82ee89e5345，审核号 1150、1151，执行 e54bf495-6eda-4d8e-b421-b25fbe67c14d。核对版本后仅注销 desk24q，after.json 服务为空、子进程退出，frozen.json 保留确认依据，样本哈希与原值相同，cleanup.json 确认本组开发版退出。

这项实测只证明明确两项目标后的注册与使用。本次模型直接给齐参数，未自然触发纠错。未测第三方 HTTP、真实外部客户端、其他模型或设备。v7 的普通派工未触发真实执行，群内仍可出现缺依据的自然语言成功声明，不能把发送处理完毕视作正式工作完成。

## 独立交付复审

mcp_post 逐项核对 1930 的原始记录、两次请求目录、实窗、服务代次、回执与样本。发现同名参数校验失败后改为保存禁用仍被拒，以及先过滤查询值会留下完整地址中的私有路径。改为仅在唯一明确且对象一致的注册目标下，用后续批次满足目标的结果恢复校验错误。对诊断先过滤完整配置，再处理单独出现的查询键和值。b6-mcp_authorized_member.log 覆盖先错后改、保存禁用和验收，b6-build.log 为原地开发版核心与 CLI 构建。b-full.log 中外部桥测试的旧配置首次加载会补 provider_id，已改成加载后、工具调用前取字节基线，仍要求拒绝后逐字节不变。mcp_post 复核修订无剩余阻断。以上收尾改动对应组件回归，未重复发送实测请求。

build/work-check/b-final.log 中 CLI 9 通过，核心 411 通过、27 默认忽略，含带查询 URL 反射、外部桥及旧模板。五项 MCP 独立用例分别见 b4-mcp_http_registration、b4-mcp_legacy_deadline、b4-mcp_registration_template、b5-mcp_file_service、b6-mcp_authorized_member 日志，均通过。cleanup-final.json 核对本组进程和监听已释放。工作验收本地Qwen 供应商和验收模板保留，临时模型服务已停，原有配置和全部聊天保留。严格规格检查见 validate-final.log。

## 整批复核

mcp_batch_wrap 指出同名服务先禁用再启用，历史禁用可能误满足当前要求。修前 b7-before 测试退出码 0xc0000409，b7-trace.log 第 30 行定位到 online_submit 应拒绝却成功，随后清理仍占用的临时目录导致二次 panic。测试清理改为在原异常展开时记录错误，正常退出仍严格检查。现在只让当前代次、状态匹配的成功回执满足目标，历史保留供追溯，不进入当前成果。b7-after-mcp_authorized_member.log 使用实际本机文件服务，确认禁用后重新启用不再满足禁用目标，再次禁用后能提交和确认，摘要不再声称连接。b7-work.log 定向回归 26 项通过、5 项按配置隔离。b7-after-build.log 原地构建通过。mcp_post 复核通过。该边界为工具集成测试，未要求模型重复已取证的对话。
