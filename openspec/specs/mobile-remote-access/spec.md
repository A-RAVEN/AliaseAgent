# mobile-remote-access Specification

## Purpose
定义 Windows 桌面如何通过 cpolar 向已配对的手机提供当前环境的聊天服务，涵盖入口启停、扫码配对、设备授权、会话续期与撤销，以及远程聊天可访问的资源。
## Requirements
### Requirement: 桌面管理当前环境的远程入口

系统 SHALL 默认关闭远程访问。桌面和当前环境的已配对设备 SHALL 可查看隧道状态和设备、修改入口参数、启停远程访问、生成配对邀请及撤销设备。核心和移动网关 SHALL 分别只监听回环地址，cpolar 仅连接移动网关。匿名或跨来源请求 SHALL 无法调用管理接口。

#### Scenario: 首次启用与结束使用
- **WHEN** 用户在开发版开启访问、关闭窗口到托盘、重新打开窗口，最后选择关闭远程访问或退出应用
- **THEN** 托盘期间连接可用；关闭或退出会断开移动连接并释放所属资源，其它应用、其它 profile 的隧道和设备记录不受影响

#### Scenario: 重新打开桌面
- **WHEN** 桌面重启，或旧版 profile 首次启动新版
- **THEN** 仅先前明确开启的环境恢复其隧道；新旧未启用环境均保持关闭，原桌面与 USB 入口可用

#### Scenario: 从已配对设备修改当前入口
- **WHEN** 用户从当前配对设备应用修改后的隧道参数或关闭远程访问
- **THEN** 界面提示当前连接会断开；网关在重启或关闭前响应已受理，桌面可查看更新后的状态和地址

### Requirement: 使用 cpolar 固定地址或临时地址

系统 SHALL 支持已有账号授权。「预留二级子域名」留空时使用动态地址；填写 cpolar 预留名称并选择对应地区后使用固定地址。已有完整域名配置 SHALL 继续校验完整域名。成功状态须验证实际 HTTPS 入口属于本次网关。

#### Scenario: 用收藏的网址重连
- **WHEN** 用户配置已预留地址，重启 PC 桌面与隧道
- **THEN** 入口恢复同一 HTTPS origin，已有有效设备可继续使用该书签

#### Scenario: 连接失败或使用临时地址
- **WHEN** 缺少客户端、授权无效、域名与地区不符、配额不足，或临时模式重连取得新地址
- **THEN** 失败显示可操作的原因和重试入口，固定模式不得降级为随机地址；临时模式显示当前有效地址并提示地址变化后重新配对

### Requirement: 一次性扫码与浏览器设备授权

系统 SHALL 允许桌面和当前环境的已配对设备生成短时一次性配对链接，绑定当前环境和公网 origin。公开地址可显示配对引导，聊天和敏感资源需有效授权。凭据 SHALL 不出现在查询参数、日志或诊断中。

#### Scenario: 两台手机扫描同一码
- **WHEN** 两台手机同时兑换一个有效二维码，或有人重复提交、使用过期码、旧码、其它环境的码
- **THEN** 同一有效码最多签发一份设备授权，其余请求无法进入聊天；桌面或有效配对设备可生成新码

### Requirement: 服务端保护远程聊天与资源

网关 SHALL 在 HTTP 返回受保护资源前及 WebSocket 升级前鉴权，限制来源和路径。当前环境的有效配对设备 SHALL 仅可执行移动端明确允许的操作，新旧配对设备遵循相同的资源权限、业务校验和密钥脱敏规则。本机 Codex 账号管理、可执行文件路径设置、诊断与主动探测不得因配对而开放，跨群资源按当前群和来源逐项鉴权。目录选择 SHALL 只返回目录信息，文件内容 SHALL 继续按聊天引用授权。远程聊天 SHALL 继续先提供紧凑事件，按交互读取完整上下文、附件或工具详情。

#### Scenario: 直接使用公网地址
- **WHEN** 无凭据访问会话、图片、预览、管理接口或聊天 WebSocket，或有凭据但来自其它网页 Origin 发起请求
- **THEN** 会话和资源不可读、改动不可执行，且不建立到核心的聊天连接

#### Scenario: 已配对设备管理应用
- **WHEN** 更新前已配对的手机通过有效授权进入当前环境，并管理 Provider、模板和工具、场景提示词、会话、头像、工作路径或移动访问
- **THEN** 无需重新配对或单独开启管理权限；两端看到保存后的状态，并沿用同一业务校验及密钥脱敏规则

#### Scenario: 已授权手机执行聊天操作
- **WHEN** 手机在群聊中发送消息、读取已分享的图片或文件预览，并尝试访问仅限本机的管理方法或未引用的本机文件
- **THEN** 聊天及已授权引用可用。服务端拒绝仅限本机的管理调用和超出引用范围的读取

#### Scenario: 配对手机管理群主和群工作目录
- **WHEN** 用户在配对手机上打开群详情，转让群主、修复历史缺主群或切换群工作路径
- **THEN** 与桌面共用有效成员和忙碌检查。拒绝清空群主和移除当前群主。配对设备可为指定群列出 PC 文件夹并选择目录，目录选择接口只返回目录信息，文件内容仍按聊天引用单独鉴权。

### Requirement: 撤销、续期与环境隔离

系统 SHALL 逐台持久化管理设备授权，校验有效期与撤销状态。操作一个设备或 profile 只影响相应授权。

#### Scenario: 撤销正在聊天的手机
- **WHEN** PC 撤销一台正保持 WebSocket 且可能正在续期的手机
- **THEN** 已有连接被关闭，该设备不能续期或读取下一份资源；另一台已配对手机继续使用

#### Scenario: 跨环境与关闭后重开
- **WHEN** 手机尝试将开发版授权用于日常版，随后重新打开原环境同一固定入口
- **THEN** 其它环境拒绝该授权；原环境可用有效设备凭据续期，过期设备须重新扫码

### Requirement: 配对设备按授权导航跨群关系

移动端 SHALL 对层级、外部参与和请求引用逐资源鉴权。新增跨群管理、代发、原始上下文及诊断接口默认不进入远程白名单。已授权聊天范围内可查看层级、来源和公开结果。

#### Scenario: 有权查看两群
- **WHEN** 已配对设备与桌面先后在同一数据根打开授权的父群和子群
- **THEN** 双端显示一致的群身份、回到上级的入口、外部群主标志、实际内部回复者及可见结果，不显示虚构的外部运行活动

#### Scenario: 无权查看来源
- **WHEN** 设备权限不含来源群、授权已撤销或请求伪造跨群引用
- **THEN** 不返回受限群名、ID、消息、文件、私有上下文或诊断，不允许经列表、事件或深链间接获取。已授权目标群的公开发言仍按本群权限显示

### Requirement: 按环境追溯移动入口故障

系统 SHALL 为每次移动入口异常提供可按环境、启动标识和隧道代次关联的本地脱敏记录。现有管理 CLI 的 `mobile status` 和桌面移动访问 SHALL 区分当前状态与最近故障，保留已有状态字段。诊断 SHALL 有界保存，独立于临时隧道配置和子进程的生命周期。

#### Scenario: 入口恢复后排查刚才的断线
- **WHEN** 已就绪的隧道发生异常，随后恢复并清理了临时配置
- **THEN** 本地记录仍可还原首次异常的时间与分类、进程身份、验证结果、是否由应用结束进程、退出码或不可得原因、重试次数和恢复时间。CLI 能读出当前已就绪和上一次故障，桌面呈现相符的恢复结果

#### Scenario: 异常输出和记录写入失败
- **WHEN** 子进程输出包含密钥或地址的未知错误，或记录目录暂不可写
- **THEN** 新增诊断只保留允许的分类和元数据，不记录原始行、完整地址、密钥、票据、挑战值、邀请或聊天内容。写入失败可由本机状态和壳日志识别，不触发隧道重启

#### Scenario: 区分手机心跳与公网探测
- **WHEN** 手机 WebSocket 心跳超时、PC 对公网入口的验证失败或 cpolar 进程退出
- **THEN** 诊断 SHALL 分别标明可观测的连接层次、事件来源和时间，区分启动验证、稳态探测及故障复核。缺失的手机侧事件标为未知，不能用设备续期时间推算心跳。读取本机状态不得额外触发公网访问

#### Scenario: 手机掉线但隧道仍可用
- **WHEN** 一台手机心跳超时，所属 cpolar 进程和监听仍在，原址验证成功
- **THEN** 仅该手机按原有策略恢复连接，不因单台设备超时结束隧道、重置配对或断开其他设备。公网验证成功不代表手机已恢复

### Requirement: 对仍存活的隧道优先原地恢复

系统 SHALL 分开判断 cpolar 进程存活、本地监听和当前公网地址的实际可用性。单条错误日志、单次超时或输出流结束 MUST NOT 单独触发杀进程、撤销配对或重建。恢复中 SHALL 暂停生成新邀请，只有验证成功的当前入口才能报告就绪。

#### Scenario: 网络波动后同址恢复
- **WHEN** 已就绪进程仍存活且监听正常，连续出现错误日志或瞬时探测超时，随后在恢复窗口内通过原址验证
- **THEN** 进程 PID 和代次不变，主动重启次数为零，既有有效连接不因重复绑定而断开，已掉线的有效设备可在原址恢复且无需扫码

#### Scenario: 持续不可达或进程退出
- **WHEN** 进程仍在但达到恢复时限与连续验证失败门槛，或者确认进程已退出或本地监听丢失
- **THEN** 前者须同时满足两个门槛才可主动重建，后两者无需等待宽限。系统记录真实触发条件，确认前一代释放后再启动，短暂就绪不清零退避，同一环境最多运行一个所属隧道进程

#### Scenario: 确定配置错误与反复出现的未知告警
- **WHEN** 服务明确拒绝账号、配额或固定域名配置，或仅出现无法归类的错误文本
- **THEN** 仅对已确认的配置问题提示对应处理方法并停止快速重启，允许通过桌面和 CLI 重新应用设置。未知告警进入可恢复判断，不推断配额冲突，不更改另一环境的运行状态

#### Scenario: 观察期间关闭入口或更换设置
- **WHEN** 用户在探测、启动或退避期间关闭入口、退出应用或应用新配置，旧代验证稍后返回成功
- **THEN** 旧进程、监听和重试被收回，迟到结果不能恢复旧地址、覆盖新状态或签发旧邀请。撤销设备在恢复过程中同样生效

### Requirement: 区分同址恢复和已验证的入口变动

系统 SHALL 仅在当前环境和原 HTTPS origin 继续接受有效的原设备凭据。公网验证 SHALL 校验当前代网关的挑战，不跟随重定向。地址不匹配时 MUST NOT 自动迁移设备授权。

#### Scenario: 临时入口变更
- **WHEN** 入口重新建立并验证得到与先前不同的临时地址
- **THEN** PC 与管理 CLI 标明地址已变化及需要重新配对，提示可配置已有预留域名。旧邀请、短会话和连接失效，旧凭据不得用于新址。只见到网络超时的手机不能擅自替换地址或宣称设备已被撤销

#### Scenario: 验证不通过或固定地址不符
- **WHEN** 候选地址返回错误的挑战内容、重定向或与用户预留的域名不符
- **THEN** 不将该候选地址置为就绪，不在该地址发放邀请或接受设备授权，固定地址不自动切换成临时地址。挑战内容不符时立即停止信任该地址

### Requirement: Mobile RPC allowlist alignment for public task process and video analysis defaults
`check_mobile` SHALL allow paired mobile clients to call `group.task.get` when `publicOnly` is explicitly `true` (rejecting non-`publicOnly` mobile calls with `-32602` so unredacted receipts remain desktop-only) and SHALL allow `videoAnalysis.setDefault` (matching `videoGeneration.setDefault` and `imageGeneration.setDefault`).

#### Scenario: Mobile client expands public group process row via group.task.get
- **WHEN** a paired mobile client invokes `group.task.get` with `publicOnly: true`
- **THEN** the core accepts the request and returns the public process evidence instead of `-32601 Method not found`
- **AND** when a paired mobile client invokes `group.task.get` without `publicOnly: true`, the core rejects it with `-32602`.

#### Scenario: Mobile client updates default video analysis model
- **WHEN** a paired mobile client invokes `videoAnalysis.setDefault`
- **THEN** the core accepts the request under the same mobile management policy as `videoGeneration.setDefault` and `imageGeneration.setDefault`.

