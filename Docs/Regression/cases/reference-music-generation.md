# reference-music-generation

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-ee27de6efcc5e5c2.9dfbcd3c31c6d9c4 未配置服务或暂时离线

**音乐生成只调用显式配置的独立外部服务** · generate-music-from-references (ADDED)

- **WHEN** 用户或 Agent 使用音乐功能而未配置外部生成服务或配置服务暂时不可达
- **THEN** 已有的本地音频分析、转写、剪辑、回听、历史作品与本地创作计划不受影响；仅在需要提交生成时返回明确不可用原因，不扫描本机端口、不触发下载安装、不自动转发到其他服务

### S-cf695e620b73800b.b4d13b59fd6444d1 外部服务与应用位于同一台机器

**音乐生成只调用显式配置的独立外部服务** · generate-music-from-references (ADDED)

- **WHEN** 用户独立运行本机 ACE-Step 1.5 API（如 `http://127.0.0.1:8001`）并在设置中显式配置该接口
- **THEN** 宿主仍按选段授权范围裁切并发送素材；取消作业、禁用或移除配置不得影响外部服务进程、权重或历史已交付作品的可播放性

### S-0df9e3e483bfdf92.124975e5f347009f 保留质感另写旋律与改编隔离

**适配器独立能力声明与本地创作计划** · generate-music-from-references (ADDED)

- **WHEN** 用户选中参考音频片段并指定 `style_reference`（另写旋律）或 `source_adaptation`（翻唱/局部重绘）
- **THEN** `acestep_v15` 适配器分别映射到隔离字段（`reference_audio` + `task_type=text2music` 对照 `src_audio` + `task_type=cover|repaint`）；若目标后端缺少所选模式能力，则本地保存计划并标出缺口，不发送媒体、不静默切换模式、不把计划当作已成曲

### S-141f4b9d5451ee8f.15af2b886fbde5c3 多来源超出单参考后端能力

**适配器独立能力声明与本地创作计划** · generate-music-from-references (ADDED)

- **WHEN** 用户通过 `music.plan` 同时选择两份音频片段（如 `theme.wav` 鼓点与 `variation.wav` 音色）而目标后端声明 `multiSource=false`
- **THEN** 计划保留两份来源并明确报告缺失 `multiSource` 能力与不可提交状态，绝不静默丢弃任一来源或上传未选全曲；修改任一来源或区间后递增计划版本并令旧授权绑定失效

### S-02ed808027c703c0.404ea40352ab905f 提交中断、重连与无远端取消能力的诚实状态

**受控裁切提交、幂等占位与可恢复异步作业** · generate-music-from-references (ADDED)

- **WHEN** 上游提交响应超时导致受理未知，或用户在 `remoteCancel=false` 后端（如 ACE-Step 1.5）发起取消
- **THEN** 受理未知时仅标记 `unknown` 并禁止自动重投；恢复仅按已保存的 `remoteTaskId` 查询或重新取回媒体；无远端取消接口时停止本地自动轮询并明确报告远端未确认取消、仍可能继续执行，禁止声称已取消或免单

### S-2134c6aeb8f10851.eab9696e34946356 取回损坏或未分享时的隔离

**成曲校验、私有试听与原声 A/B 对照交付** · generate-music-from-references (ADDED)

- **WHEN** 远端返回无效媒体字节、下载中断或作业完成后尚未显式分享
- **THEN** 损坏/中断标记为 `retrieval_failed` 并支持仅恢复取回而不重新生成；有效成曲在显式分享前保持私有，其他成员与跨群无权访问，绝不以模拟响应或文字说明顶替真实成曲
