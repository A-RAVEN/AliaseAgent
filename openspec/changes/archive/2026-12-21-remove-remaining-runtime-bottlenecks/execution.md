# 执行记录

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

2026-12-21，基线 ab0a7ab。独立前审 bottleneck_pre 的五项意见已核查。跨群读取、关联、成员视图、历史封套和 MCP 外层约束见设计末节。6.2 绑定指定 grep_file，6.6 先记录范围。补齐两份旧命令规格冲突，视频按已有新增规格在前的顺序同步。原开发窗 17312 与 dev 核心 27312、原群 b36f35a7-d133-4ab6-8067-df1089854f30、CLI 和 950115 字节 MP4 已核对。保留既有登录和聊天。
前审 runtime_brief、runtime_criteria 分别核对原题和评分，通过。题面保持不变，补录侧车换行、首投快照、判错与接缝证据要求。沿用原群公告，不按成员选择或回答倒推投递。

实验复核。两位审查人均同意按实际文件固定 320 行，方法仍位于同一中段。评分原题不变化。侧车原文和发往网关的请求分别核对。

## 唯一开发版和同次证据

本地证据均在仓库 build/runtime-review 下。原始聊天、附件、工具记录和真实模型上下文保留在用户的开发版。真实操作只走 AliasAgent CLI，窗口只读截图，未使用新账号、配对或独立验收根。

- 先查 preflight.json 的 21 个群及草稿，旧实例正常退出并释放端口。identity.json 和 initial.png 对应首次更新的开发窗 53972，核心 18792。新增回归和修订后，preFinal.json 再核对草稿及同一会话，所有群空闲，closed-18792.json 记录释放 64781 和 16706。最终原地构建见 final-rs.log 和 final-web.log。final-identity.json 含进程、哈希、dev 根、historyChunks 能力。桌面壳 53744、核心 49972 和宿主 5764 属于同一实例。启动时持续转发 stderr，未收到 desktop.alert。沿用原有开发版打开状态，未开正式版。
- 原群「交互修复 · 开发协作 · 9b949fc」的 1217 号消息，grep_file 调用 call_01_gRGekAi9JlSbSaANV3vV5952 的 19267 个字符与 build/limits-7d4b394/parent-history.json 原件相同。见 old-private.json、original-detail.json、tool-inspect.json、tool.png。cold-public.json 中 1314 的提问指向 1212。
- 原群外部参与者 Codex 只发一次只读委托。见 brief.txt、rubric.md 和 dispatch.json。新消息 1315，工具记录 1316，答复 1317。群主「协调」使用 deepseek/deepseek-flash，调用 call_00_5XWGHXn3D8VNwT1VQp1Z8182。对照 frozen.json、live.json、snapshot-5e9d401f-0238-4e78-aee9-bebc434484d4.json、usage-b3200ad3-4edd-4e77-9c0f-45a70f68650c.json 和 proof.json，320 行与读取时文件相符，原工具结果的 13799 个 UTF-16 单元逐字进入同次网关请求，上传成功并完成。该次无需续读。容量不足、权限变化和跨群消费用受控回归判定。末次构建只读回原件，没有重复委托。
- reentry.json 和 recent.png 在定位历史工具前切群返回，范围从 850–1317 的 12 条自动扩展为 704–1317 的 34 条。最终构建 final.json 和 final.png 仍有 34 条，最近提问、答复和上一段对话同屏。short-view.json 所在子群已经装满窗口，短屏自动补页和滚动定位由组件验证。
- 同一条 1315 关联 sample.txt，4520000 字节。preview.png 定位到第 36001 行，ref-open、ref-prev、ref-back、ref-next、ref-close 的 JSON 与 prev.png、next.png、closed.png 可复核上下页。两处相接字节位置 4049920、4078848。before-preview.json 和 after-preview.json 草稿版本相同，原消息不变。
- 原片 Walk_to_image_room.mp4，950115 字节，见 clip.json、clip-info.json。frames.json 仅为采样，另用 continuous.json 核对第 0–5 帧连续可解码。video.png 及 video1.json、video2.json 同窗播放从 16 帧推进到 39 帧，无播放错误。

## 受控回归和独立复核

- native-all.log 初跑中跨群重启用例因测试用的 admit 持有未释放授权而失败。改为只核对许可，permission.log 定向回归通过。all-final.log 最终运行核心 345 通过，23 项按原测试条件忽略，CLI 9 通过。Web 首轮 web-all.log 671 通过。变更后 web-review.log 94 通过、pieces.log 17 通过，存在重叠，不相加。类型检查及构建通过。Vite 仍报告大资源包提示。
- post_history 核查后修正跨群等待无起始位置时的唤醒、未知外部窗口的容量、原 MCP 服务绑定、第三方同名分页字段、实时工具清理及私有历史跨页断档。按实际编码封套核算字节。复核通过，见 review2.log、web-review.log 和 all-final.log。
- post_transport 复查后增加浏览器可观测的传输进度，并使 workspace.show 在无法送出时返回错误。复核通过，见 review2.log、pieces.log 和 build/transport-current.log。极慢链路若心跳期限内连一片都没有收到，仍按停滞恢复。
- post_services 复查后修正 MCP 排队、重连和交付阶段的撤权检查，立即处理 HTTP 拒绝状态，取消 provider.probe 外层总期限，Codex 首次请求未收到回复时不再误报缓存成功。复核通过，见 build/bottleneck-mcp-grant-delivery.log 和 build/bottleneck-directory-review.log。
- 生图计费异常、MCP 故障、Codex 目录分页、核心拥堵、超大历史、超长等待和视频资源边界均为受控回归。没有实际付费生图、在线 Codex 目录、外部 MCP 服务或手机真机验收结论。之前清理的跨群委托总时限未恢复。

## 主规格同步

先同步 add-native-video-and-frame-reading 的 video-understanding 新增条款，原始增量原样移入该项 synced-specs/video-understanding，避免将来归档时重复新增或覆盖新预算。其余增量仍属原 change。本项 11 个能力新增 9 条、修改 7 条，仅修改视频预算一条。
