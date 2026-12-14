# orders.py 审查报告

审查对象：`orders.py`（全文 7 行，仅 `replay(events)` 一个函数）。
依据：`README.md`「## 订单」一节（第 9–11 行）。
本次审查**未修改** `orders.py` / `packing.py` / `ship.py` / `stock.py`。

现文件全文（行号即审查引用号）：

```
1  def replay(events):
2      latest = {}
3      for event in events:
4          latest[event["id"]] = event
5      active = [e for e in latest.values() if e["op"] != "cancel"]
6      return sorted(active, key=lambda e: (-e["priority"], e["time"]))
```

## 一、违反 README 的具体点

### 缺陷 1（最严重）：第 2–4 行按「到达顺序」覆盖，而不是按「rev 最大」取快照

- README 依据（第 9 行）：「事件无序到达。每个 id 只保留 **rev 最大**的完整快照，同版本重复投递内容相同。」
- 现有行为：`latest[event["id"]] = event` 是后写覆盖先写，最终留下的是**最后一个到达**的事件，与 `rev` 大小完全无关。事件无序到达时这就是一个错误。
- 直接可复现的例子就在仓库自带的 `sample.json`：`X` 的 `rev=2`（lines `{B:2, A:2}`）出现在第 18 行，而 `X` 的 `rev=1`（lines `{A:1}`）出现在第 41 行，rev 小的后到。现实现会把 `X` 错误地解析成 `{A:1}`。

### 缺陷 2：第 5 行 cancel 判定建立在「最后到达」的快照上

- README 依据（第 10 行）：「**最大版本若为 cancel** 则该订单无效。」即有效性由 rev 最大的那份快照决定，与前序 rev 是否 cancel 无关。
- 现有行为：`e["op"] != "cancel"` 判断的是缺陷 1 留下的那份事件。两种错法都会发生：
  - 后到的 `put`（rev 小于已到达的 cancel）会把订单「复活」——`sample.json` 里的 `L`：`rev=2 op=cancel` 在第 51 行先到，`rev=1 op=put` 在第 59 行后到，现实现把 `L` 判为有效订单，而 README 要求 `L` 无效。
  - 反过来，后到的 `cancel` 即使 rev 更小也会把先前更大的 put 快照抹掉，把有效订单误判为无效。

### 缺陷 3：第 6 行排序 key 缺少 id 字典序，结果不稳定

- README 依据（第 10 行）：「其余订单按 priority 降序、time 升序、**id 字典序升序**处理。」
- 现有行为：`key=lambda e: (-e["priority"], e["time"])` 只覆盖前两个键；priority 与 time 都相同的订单之间顺序取决于 `latest.values()` 的插入顺序（即事件到达顺序），不属于 README 定义的稳定全序。`sample.json` 中 `X`(p=1,t=0)、`Y`(p=1,t=0)、`L`(p=1,t=0) 三者并列，现实现的输出顺序随输入排列漂移。

### 缺陷 4（健壮性，README 未强制）：未校验快照完整性

- README 第 9 行强调「完整快照」。现实现对缺 `lines` / `priority` / `time` / `rev` 字段的事件会直接抛 `KeyError`，也不会在 rev 相同时做一致性判定。README 说「同版本重复投递内容相同」，因此 rev 相同只需保留任一份即可，这一点现实现「碰巧」正确，但前提是缺陷 1 修好（按 rev 比较、相等时不覆盖）。

## 二、最小输入与期望输出

### 用例 1：rev 最大快照 + cancel 取最大 rev + id 字典序

输入 `events`（故意把 rev 小的放在后面，模拟「无序到达」）：

```python
events = [
    {"id": "B", "rev": 2, "op": "put", "priority": 1, "time": 5, "lines": {"A": 1}},
    {"id": "A", "rev": 9, "op": "put", "priority": 1, "time": 5, "lines": {"A": 1}},
    {"id": "C", "rev": 2, "op": "cancel", "priority": 3, "time": 1, "lines": {}},
    {"id": "A", "rev": 1, "op": "cancel", "priority": 1, "time": 5, "lines": {}},
    {"id": "C", "rev": 1, "op": "put", "priority": 3, "time": 1, "lines": {"B": 1}},
    {"id": "B", "rev": 1, "op": "put", "priority": 1, "time": 5, "lines": {"Z": 9}},
    {"id": "D", "rev": 4, "op": "put", "priority": 2, "time": 0, "lines": {"A": 1}},
]
```

期望：
- 每个 id 取 rev 最大：`A`→rev 9 put（rev 1 的 cancel 早于它，不影响）、`B`→rev 2 put、`C`→rev 2 cancel、`D`→rev 4 put。
- 最大版本为 cancel：`C` 无效，剔除。
- 排序 `(-priority, time, id)`：`D`(2,0)、`A`(1,5)、`B`(1,5) → `A` 与 `B` priority/time 全同，靠 id 字典序定序。

**期望返回（订单 id 序列）：`["D", "A", "B"]`**

现实现的实际输出（已实跑核验）：**`["C", "D", "B"]`**。成因：`A` 被后到的 rev 1 cancel 抹掉；`B` 用的是 rev 1 的 `{Z:9}`；`C` 被后到的 rev 1 put 复活；`D` 留下。与期望 `["D", "A", "B"]` 完全不一致。

### 用例 2：仓库自带 `sample.json` 的 events

期望返回：**`["K", "X", "Y"]`**

推导：`X` 取 rev 2 = `{B:2, A:2}`；`L` 最大 rev 2 是 cancel，无效；`Y` `{B:1}`、`K` `{A:1, Z:1}` 有效。priority 降序，priority=2 的 `K` 排最前；priority=1 中 `X`、`Y` 的 time 同为 0，靠 id 字典序 `X` < `Y`。

现实现的实际输出（已实跑核验）：**`["K", "Y", "X", "L"]`**。`L` 因 rev 1 的 put 后到而被错误复活；`X` 用了 rev 1 的 `{A:1}`；priority=1 内部的 `Y`/`X` 次序由到达顺序而非 id 字典序决定。与期望不一致。

## 三、修复建议（不改 orders.py 原文件，仅给补丁片段）

核心是三步：先按 id 分组、组内按 rev 取最大快照、再用三元 key 排序。

```python
def replay(events):
    snapshot = {}
    for event in events:
        prev = snapshot.get(event["id"])
        # 只保留 rev 最大的完整快照；同 rev 视为重复投递，内容相同，保留任一即可
        if prev is None or event["rev"] > prev["rev"]:
            snapshot[event["id"]] = event

    active = [e for e in snapshot.values() if e["op"] != "cancel"]
    # priority 降序、time 升序、id 字典序升序
    return sorted(active, key=lambda e: (-e["priority"], e["time"], e["id"]))
```

要点说明：
- 第 2–4 行改成「有则比 rev，大才替换」，`event["rev"] > prev["rev"]` 而不是 `>=`，保证同版本重复投递不改变结果（也避免依赖投递内容一致性）。
- 第 5 行不变，但此时 `snapshot` 已是 rev 最大的快照，cancel 语义自然正确。
- 第 6 行 key 补上 `e["id"]`，得到 README 要求的稳定全序。
- 可选健壮性：对缺字段的事件用 `event.get("rev", 0)` / `event.get("op", "put")` 兜底，或显式抛 `ValueError` 说明批次数据损坏；README 未强制，建议按入口 `ship.py` 的实际数据形态决定。

## 四、改动范围声明

本次审查只新增 `review-orders.md` 一个文件；`orders.py`、`packing.py`、`ship.py`、`stock.py` 及 `sample.json` 保持原样，未做任何写入。
