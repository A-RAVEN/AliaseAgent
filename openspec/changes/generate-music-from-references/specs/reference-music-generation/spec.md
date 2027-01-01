## ADDED Requirements

### Requirement: 音乐生成只调用显式配置的独立外部服务

AliasAgent SHALL 仅通过用户在 `config.json` 中显式配置的外部音乐生成服务接口提交请求（包括同机自部署的 ACE-Step 1.5 HTTP REST API）。主程序、CLI、Web 与随附构建清单 MUST NOT 内置、下载、部署、自动探测、启动、停止或更新音乐生成大模型及其推理环境。外部服务的部署位置不改变授权与外发披露要求。

#### Scenario: 未配置服务或暂时离线

- **WHEN** 用户或 Agent 使用音乐功能而未配置外部生成服务或配置服务暂时不可达
- **THEN** 已有的本地音频分析、转写、剪辑、回听、历史作品与本地创作计划不受影响；仅在需要提交生成时返回明确不可用原因，不扫描本机端口、不触发下载安装、不自动转发到其他服务

#### Scenario: 外部服务与应用位于同一台机器

- **WHEN** 用户独立运行本机 ACE-Step 1.5 API（如 `http://127.0.0.1:8001`）并在设置中显式配置该接口
- **THEN** 宿主仍按选段授权范围裁切并发送素材；取消作业、禁用或移除配置不得影响外部服务进程、权重或历史已交付作品的可播放性

### Requirement: 适配器独立能力声明与本地创作计划

独立协议 crate `music-generation` SHALL 为每个适配器显式声明 `styleReference`、`sourceAdaptation`、`rhythmControl`、`multiSource`、`textOnly`、`remoteCancel` 与 `asyncRecovery` 能力，禁止凭模型名称或通用音频字段推断能力。宿主 SHALL 提供纯本地 `music.plan` 入口，按来源绑定精确选段 `[startMs, endMs)`、目标、保留项、变更项、外发范围与费用说明，并生成版本号与授权绑定哈希。

#### Scenario: 保留质感另写旋律与改编隔离

- **WHEN** 用户选中参考音频片段并指定 `style_reference`（另写旋律）或 `source_adaptation`（翻唱/局部重绘）
- **THEN** `acestep_v15` 适配器分别映射到隔离字段（`reference_audio` + `task_type=text2music` 对照 `src_audio` + `task_type=cover|repaint`）；若目标后端缺少所选模式能力，则本地保存计划并标出缺口，不发送媒体、不静默切换模式、不把计划当作已成曲

#### Scenario: 多来源超出单参考后端能力

- **WHEN** 用户通过 `music.plan` 同时选择两份音频片段（如 `theme.wav` 鼓点与 `variation.wav` 音色）而目标后端声明 `multiSource=false`
- **THEN** 计划保留两份来源并明确报告缺失 `multiSource` 能力与不可提交状态，绝不静默丢弃任一来源或上传未选全曲；修改任一来源或区间后递增计划版本并令旧授权绑定失效

### Requirement: 受控裁切提交、幂等占位与可恢复异步作业

宿主 SHALL 提供不与既有本地分析 `music.cancel` 冲突的异步作业入口（`music.generation.catalog`、`music.generate`、`music.generation.list`、`music.generation.get`、`music.generation.cancel`、`music.generation.recover`）及等价 CLI 与 opt-in 成员工具。提交前 MUST 复核成员/群工作权限、计划版本与来源可见性，仅裁切已授权区间 `[startMs, endMs)`，并在发送唯一一次上游请求前落库 `(sid, clientSendId)` 幂等占位与冻结目标。

#### Scenario: 提交中断、重连与无远端取消能力的诚实状态

- **WHEN** 上游提交响应超时导致受理未知，或用户在 `remoteCancel=false` 后端（如 ACE-Step 1.5）发起取消
- **THEN** 受理未知时仅标记 `unknown` 并禁止自动重投；恢复仅按已保存的 `remoteTaskId` 查询或重新取回媒体；无远端取消接口时停止本地自动轮询并明确报告远端未确认取消、仍可能继续执行，禁止声称已取消或免单

### Requirement: 成曲校验、私有试听与原声 A/B 对照交付

宿主 SHALL 对从外部服务同源下载的音频字节执行格式与 FFmpeg 有效采样校验，通过后写入媒体库与 `audio_outputs`（精确记录来源 `audioId`/`sha256`/区间与作业 ID），默认为发起方私有。原消息处 SHALL 仅保留单一清晰状态，支持私有试听、复用 `MusicPanel` 与原参考选段 A/B 对比，并仅经显式操作公开分享。

#### Scenario: 取回损坏或未分享时的隔离

- **WHEN** 远端返回无效媒体字节、下载中断或作业完成后尚未显式分享
- **THEN** 损坏/中断标记为 `retrieval_failed` 并支持仅恢复取回而不重新生成；有效成曲在显式分享前保持私有，其他成员与跨群无权访问，绝不以模拟响应或文字说明顶替真实成曲
