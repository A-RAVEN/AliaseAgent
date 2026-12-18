# 整理模板实施记录

> **2026-12-17 复审更正。** 保留真实双模型请求及删除后读回。改名后删除前的手机状态待补（S1）。后续回查对压缩收益的影响另验（R2）。见[统一修复与验收](../2026-12-19-resolve-archive-review-findings/acceptance.md)。以下为原始记录。

## 基线与待核对项

复用[前次真实记录](../2026-12-16-reuse-compaction-results/implementation.md)的 6542d3be-31ba-4bfe-bae5-a9afd1c045f0 群。field / deepseek/deepseek-flash，128000 窗口，T 1280、W 96000。成员 d70a9c4c-6a38-4eeb-98a8-5976bb35493e 的 5 次 L1 和 1 次 L2 输入共 35345，输出依次为 294、433、440、329、838、513。首次上卷时连续 L1 成本 1496。原系统要求忠实精简，参考只作指代，Markdown 署名按每批本人可见作者核对。未配置时保持原提示及指纹。没有单价，不推算货币费用。

新增断言包括只改风格和独立目标、同群双成员隔离、按层组合、预览与版本、目标变动、跨模型收益、较小窗口、重开旧节点及双端读回。阈值自检沿用[设计](design.md)五问，选段与等待始终用工作窗口，整理窗口只决定请求装载。

## 实现与边界

2026-12-16，基线 b937843。沿用每次成员实例加载时的配置快照。只解析一层，目标的静态提示、服务、模型和生效窗口参与生成。凭据由经过核对的服务提供，摘要请求的工具目录为空。模板保存时绑定去向，服务身份、地址或目标模型变化会停止发送，须回到使用方核对。改名只开放给被引用、未被会话或在册成员直接使用的非默认整理模板。模板编辑和管理 CLI 共用 template.list 的 compactionPreview，展示静态组合与动态作者规则的占位说明。

选段仍由原模型执行。生成前用实际整理模型核算，减少可选参考，沿原安全边界分批。在途使用同一快照，发送与发布时复查去向，所有分段验证后才能写回。每次调用在 context.usage.list 留下用量、阶段和版本。group.view 只返回该成员最近两层的生成元数据。原来没有版本的节点不追补。清空引用和三项说明后，新生成回到内置规则。修改偏好不会触发全量重压。

## 真实网关

使用现有 AliasAgent 管理 CLI 的 test 配置，端口 49174，数据根为 %TEMP%/aliasagent-calibration/aliasagent-test-usage。原始请求与回执保留在上级目录 ct-*.in 和 ct-*.out。调用 template.list、provider.probe、config.get、config.save、template.derive、group.create、group.member.add、group.send、group.task.get、context.usage.list、group.view、template.patch、workspace.show。探测 field 确认有第二模型，再通过 config.save 把测试根模型目录恢复为原空列表，沿用原密钥。工作模板显式设置 51200 作为本次实验的保守窗口，1% 触发，75% 等待。两位成员的主请求都读到 T 为 512、W 为 38400。该窗口不是供应商模型的上限。

群 41ed6bd5-6935-4c82-a50d-e71cd07e76e0，林舟 2ca0eb85-6f23-484d-af04-db61ed6b6f09，沈月 ad379835-308a-49e6-b978-e7546f799d55。ct-batch-1 至 4 是四份独立的虚构馆藏清单。两位成员均用 deepseek/deepseek-flash 工作。林舟只设偏好，沈月引用「档案整理员」，使用同一网关的 deepseek/deepseek-v4-pro，窗口 1048576。实测结果见[逐次回执](evidence/attempts.json)和[实际进入后续请求的片段](evidence/projections.json)。

| 成员 | 前两份合格 L1 输出 | 首次 L2 输出 | L2 替换前后本地估算 | 实际进入请求的标题 |
| --- | --- | --- | --- | --- |
| 林舟 | 442 + 414 | 475 | 327 → 177 | 现场记录、决定与理由 |
| 沈月 | 277 + 469 | 462 | 288 → 175 | 审核记录、决定与理由 |

沈月单份 L1 输出 595 也超过 T，随即上卷为 582。两层触发均未加条数限制。第四批两人均回答了许枫周三 11 时、LS-216 周五 10 时及 YZ-375 下周一 9 时。部分称谓仍会被模型误述，例如把复述的决定写成「你决定」。此处验收隔离、格式与版本，不能据此推断语义完全忠实。V4 Pro 输入拆分没有通过前一项的校准白名单，保留原始计数，actualInputTokens 为空，输出单独按网关回报统计。

含故障复核共 29 个尝试，14 次摘要有 14 个不同的出站载荷。12 次通过校验，2 次 Flash 署名未通过。序号 101 只覆盖首条用户发言却含本人标记。后续命中原分段一次，未再次出站。旧记录只能看到 unsafe_tag，于是让用量查询按成员、尝试和指纹读取已保留分段，补充首标记类别，不返回正文。重启后读到 self。检查提示发现没有本人证据时仍给本人标记示例。定制路径在这种情况下改为明确禁用标记，身份校验保持不变。

单人复核 122 包含工具轮，不能覆盖纯用户条件。随即用同一批原文、同两份模板在 93cc1917-aa70-4ff3-95b1-6ced2793d58e 群恢复原触发条件，125 和 126 均只覆盖第 120 条用户消息，两个 L1 分别生成 231 和 264，均被接纳。见[复核桌面](evidence/pc-identity.png)。混合发言的 117 仍有非法标记，保留原料。首标记类型不能定位其全部错误。未放宽签名规则或自动反复收费重试。

[实际版本](evidence/versions.json)显示编辑静态提示后，沈月的配置从 476163a1924f 更新到 7fbc2b86c4b7。旧 L1、L2 保留原版本和原请求标识。两位成员的请求、历史与分段分开保存。没有将实际历史发往第二家服务，跨服务的凭据隔离、地址变更、目标失效和小窗口由回环及组件测试覆盖。

## 回归与双端验收

- Rust 使用 cargo test --locked --offline --bins，网关组使用本机 Release sidecar.dll 及 --include-ignored。build/usage-ct-initial.log 覆盖旧格式、恢复和安全切分。ct-protocol 的一次用例将下一条用户消息当作前一工具轮，修订素材为请求及随后的工具调用。ct-budget 的 15 项通过，含阈值、身份、2250 窗口、裁减参考、分批和不可拆拒绝。ct-guard 覆盖拒绝工具、流式取消和引语。ct-fixed 复查无本人示例、实例快照和工作投影。网络失败与分段重开沿用既有第三段 HTTP 400 回环场景。
- Web 的 TemplatesPage、manage/logic、group/model、protocol 共 84 项通过。类型检查、普通及 paired-acceptance 构建通过。模板编辑器的写入与清空由组件测试和 CLI 覆盖，手机只读验证预览及成员结果，没有通过界面输入。
- Windows 桌面壳由 capture_windows_release_window.ps1 只读采集。[初版](evidence/ct-build.json)与[两层显示](evidence/pc-v3.png)、[诊断版](evidence/ct-read-build.json)与[重开](evidence/pc-reopened.png)、[修订版](evidence/ct-final-build.json)与[修改前预览](evidence/pc-preview.png)、[最终重开](evidence/ct-verify-build.json)均逐组退出 0，端口 49174、3425 已释放。一次修改后截图早于导航完成，保存在本机 ct-early-navigation.png，最终从同根重开读回。
- 关闭桌面后，使用已有 android_paired_acceptance.mjs 的 --stage2 --network-ready --group-receipts=calibration --usage-readback，复用[同一回执](evidence/receipts.json)。[配对构建](evidence/mobile-build.json)使用 rc.7 主机及 CLI，mobile-fixture worker 和 paired-acceptance Web。导航仅在 test 配对构建转发，未放开生产移动端调用 workspace.show 的权限。[采集记录](evidence/groups.jsonl)包含主机 15908、worker 42952、模拟器 48000、应用 1829。[清理](evidence/cleanup.json)确认成功。自启 ADB 41748 已关闭，5037、5558、5559、55224、19466、19445 已释放，原测试回执已复位，普通调试核心散列与最终桌面一致。保留原有 Edge 及测试数据。

| 同根对象 | Windows | 已配对 Android |
| --- | --- | --- |
| 新配置 7fbc2b86c4b7 | [预览](evidence/pc-persisted-preview.png) | [预览](evidence/android-preview.png) |
| 林舟 782121a8962a | [成员](evidence/pc-persisted-member-a.png) | [成员](evidence/android-member-a.png) |
| 沈月旧版本 476163a1924f | [成员](evidence/pc-persisted-member-b.png) | [成员](evidence/android-member-b.png) |

手机林舟截图覆盖两个版本读数与投影，底部用量未完全入镜。其主请求读数由同一回执逐字段核对。小窗口和大窗口、分段重试和异常返回的费用不按单一价格换算。

OpenSpec 全量严格校验 96 项通过。已核对证据链接、29 个尝试标识、节点所属成员、主请求阈值、版本、双端回执及 Android 截图散列。git diff --check 通过。

## 记忆风格补充验收

沿用同一测试数据根，使用本轮构建和独立的 style-* 操作标识。初始值由 compaction_styles.json 提供，首次修改风格时将风格表写入各自配置。明确保存的空表不会恢复默认值。模板仅持有风格名，核心在成员加载时解析三项内容。选用共享风格会替换模板原有的手填要求。风格只影响文字，整理模型仍由 compactionTemplate 选择。

1. 用 template.list 读到七种初始风格。template.save 创建「代码审阅」时选「软件开发」和「档案整理员」。template.derive 派生「需求跟踪」，改选「项目管理」。template.patch 成功切换到从项目管理复制的「交付复核」。
2. 用 compactionStyle.save 改为「验收记录」并修改通用要求后，使用方同步更新，版本从 00bedacb0ca8 变成 867f887fe66b。用 compactionStyle.delete 删除后，模板的风格引用消失，手填要求与两层有效提示逐字一致，版本不变。[CLI 核对记录](evidence/style-checks.json)及[修改后的桌面预览](evidence/style-pc-edit.png)保留了前后对照。
3. [桌面构建](evidence/style-1-build.json)使用 49174，壳 42968、核心 20892 与 45224。经 workspace.show 打开两份预览，使用 capture_windows_release_window.ps1 只读采集。桌面退出 0 并释放端口后，以[同一回执](evidence/style-receipts.json)启动[配对构建](evidence/style-mobile-build.json)，使用既有 android_paired_acceptance.mjs 的只读采集，未发送对话。[配对记录](evidence/style-groups.jsonl)核对两份版本，主机 47344、worker 43908、模拟器 40484、应用 1848。[清理报告](evidence/style-cleanup.json)确认成功，ADB 20312 已退出。49174、5037、5558、5559、55224、19466、19445 均已释放，原回执文件及普通核心构建已恢复。
4. Rust 的 shared_memory_styles_keep_existing_prompts_and_empty_catalog 与离线 CLI 合同测试通过，覆盖清空重开、多个引用方同步、同名冲突、原快照不变及实际分层提示组装。前端 TemplatesPage、manage/logic 共 34 项通过。普通和配对 Web 构建通过。真实界面验证只覆盖两端预览，表单输入由组件测试覆盖，写入均使用 CLI。本轮未重复发送此前已验证的真实模型请求。

| 对象 | 桌面 | 配对 Android |
| --- | --- | --- |
| 代码审阅 · 软件开发 | [已选风格](evidence/style-pc-software.png) | [已选风格](evidence/style-android-software.png) |
| 需求跟踪 · 删除后转手填 | [保留要求](evidence/style-pc-detached.png) | [保留要求](evidence/style-android-detached.png) |
