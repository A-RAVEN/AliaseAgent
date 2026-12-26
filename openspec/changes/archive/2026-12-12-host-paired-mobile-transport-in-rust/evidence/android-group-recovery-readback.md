# Android 配对群操作 G34/G35 跨端读回

> **禁止额外采集对话数据。** 仅通过现有 CLI 查原群相关成员的真实上下文和已有记录，不监听、抓取、另存、导出或复制。截图只验界面，不能单凭前端消息判定对话过程。 下文为历史记录，旧取证方法不得复用。

实际鼠标动作在独立 Android 5558 上进行。该手机通过 19454 配对，Windows 59856 的代理与 62476 的本机监听由共同启动标识、同一数据根和同一验收群交叉核对。本机工程读回按用户原序号查询公开历史和工具活动，再从同一隔离数据根的只读索引定位唯一回执键，经原生 `group.task.get` 核对，未输出键值。

在线夹具 worker 为 `android-final-acceptance.dill`，SHA-256 为 `93F31BD8C8C699CF61FD434D59A2E5D374AFB1B342AA5F635F78671E0CCF7D56`。

| 项目与阶段 | 用户序号 | 复核成员已完成的 read_file | 复核公开交付 | 值班公开交付 | 状态 |
| --- | ---: | ---: | ---: | ---: | --- |
| G34 断线前 | 9 | 1 | 1 | 0 | 值班步骤暂停，重试和结束可用 |
| G34 重连并点原步骤后 | 9 | 1 | 1 | 1 | 原任务完成，旧控制不可用 |
| G35 断线前 | 13 | 1 | 1 | 0 | 值班步骤暂停，重试和结束可用 |
| G35 重连并点原步骤后 | 13 | 1 | 1 | 0 | 值班步骤已结束，保留原失败历史，旧控制不可用 |

G34 在 Android [读到一条读取并进入暂停](android-g34-first-read-and-paused.png)。专用传输实际暂停后[原步骤控件不可用](android-g34-offline-paused.png)，恢复后[同一条消息的原步骤可用](android-g34-reconnected-paused.png)。点原步骤一次后曾短暂出现同步提示，未再次提交。Android 最终[读到原轮唯一值班交付](android-g34-retry-delivered.png)，[重开同一群仍显示两位成员各一次交付](android-g34-reopened-read-once.png)。[独立 Windows 界面](desktop-android-g34-retry-readback.png)读回同一终态。

G35 在 Android [读到复核成员的原工具卡和暂停状态](android-g35-first-read-and-paused.png)，[实测断线时暂停步骤无操作入口](android-g35-offline-paused.png)，[恢复后回到相同原步骤](android-g35-reconnected-paused.png)。真实点击「结束此步骤」一次后，[原值班步骤显示「本次纠正已结束」](android-g35-step-ended.png)。[手机重开同一群仍只有一次原始读取](android-g35-reopened-read-once.png)，[独立 Windows 界面](desktop-android-g35-end-readback.png)读回同一终态。
