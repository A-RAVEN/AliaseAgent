## Why

开发协作群在最高推理档连续于 16,000 token 停止，模型目录标明可输出 393,216。用户要求清理没有合理依据的上限。长任务应持续执行，用户不必拆单或手动调参数。若上游真的截断，显示未完成及原因，保留记录供重试。

## What Changes

按模型和剩余窗口决定请求，按进度、取消和资源使用管理传输、调度、附件与工具。取消固定轮数、条数、文件大小和静默淘汰。保留协议、授权、资源和预览边界。

## Capabilities

### New Capabilities
- `runtime-capacity` 处理持续工作、群协作和分页的容量约束。

### Modified Capabilities
- `cross-group-collaboration` 让委托按实际授权和终态结束，移除固定运行期限。
- `group-task-authorization` 区分单次等待与工作授权有效期。
- `model-gateway` 动态输出和空闲超时。
- `extended-thinking` 推理强度与输出解耦。
- `context-compaction` 分离规划与真实请求。
- `http-client-tests` 测试动态输出。
- `ffi-bridge` 保留旧入口并增加可指定输出上限的传输入口。
- `sse-parser-tests` 残缺工具不得交给执行层。
- `file-edit-tools` 文件大小与编辑数量。

## Impact

涉及 Rust、Sidecar、Web、工具说明与回归。配套库原地构建，保留旧 C 接口，现有数据与登录不变。
