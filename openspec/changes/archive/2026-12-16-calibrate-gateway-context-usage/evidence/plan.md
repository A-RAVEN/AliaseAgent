# 对照前冻结

基线见 baseline.json。2026-12-15，测试根 %TEMP%/aliasagent-calibration/aliasagent-test-usage，桌面 38080、host 45392、worker 8780、Magpie 34804。读回 CLI test 49174 的 group.view 与 context.usage.list，以 attemptId 对齐。group.send 返回的 clientSendId 分别为 usage-base-manifest、usage-base-file、usage-duo。基线组清理后进程及 49174、3425 已释放。

同一份摘要请求载荷指纹 e27b894b… 在两次独立尝试中均为 5525，第二次 = 149 + 5376 + 0。标量 149 不代表完整输入。这为 field 的 deepseek/deepseek-flash 经本机 Magpie /messages 的缓存读取互斥口径提供依据，写入非零和其他上游未经真实验证。两次均返回正常网关终态，但后续身份校验未通过，禁止算成成功发布。原路径未区分 JSON 解析、结构和人称证据错误，先补脱敏诊断。若再次失败按具体校验点处理，若正常则仅说明新回复合法，不能反推旧回复原因。

预测冻结在独立请求前。探索组仅一次主调用后立即接工具结果，尚无可证完整前缀指纹，不以此宣称命中。测试范围为同一提供方、模型、协议与本地路由，普通主调用与工具续轮分列。对照使用两个新增独立群，分别以中文加代码、英文加 JSON 及不同文件核对，另测图片、不可复用前缀与多轮摘要。辅助请求不启用。基线与候选在同一业务请求上比较，按 validation.md 的条件逐类判定。图片、缺字段、非零缓存创建和无证据路由均不在首版启用范围。
