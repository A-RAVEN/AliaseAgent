# stock.py 审查报告（对照 README「## 拣货」）

审查对象：`stock.py`（`allocate(orders, stock)`，共 12 行）。
依据：README 第 13–15 行「## 拣货」一节。

> README「拣货」原文要点：
> - 「按订单顺序尝试配货。」（第 14 行前半）
> - 「库存恰好满足也可出库。」（第 14 行）
> - 「不存在的 SKU 视为零，缺货时整单留待下次，不能消耗库存。」（第 14 行）
> - 「返回已配订单、待配订单 ID 和剩余库存。不原地修改调用方的库存和订单。」（第 15 行）

被审查代码（原样，未改动）：

```python
1  def allocate(orders, stock):
2      balance = stock.copy()
3      ready, held = [], []
4      for order in orders:
5          for sku, count in order["lines"].items():
6              if balance.get(sku, 0) <= count:
7                  held.append(order["id"])
8                  break
9              balance[sku] -= count
10         else:
11             ready.append(order)
12     return ready, held, balance
```

---

## 一、违反点（按行号定位）

### 缺陷 1（决定性）：第 6 行 `<=` 把「库存恰好满足」判成缺货

- **行号**：`stock.py:6` — `if balance.get(sku, 0) <= count:`
- **README 依据**：第 14 行「库存恰好满足也可出库。」只有 `balance < count`（严格小于）才算缺货；`balance == count` 应当照常出库并把该 SKU 扣到 0。
- **现有行为**：当 `balance.get(sku, 0) == count` 时进入 `if` 分支、把订单放进 `held` 并 `break`，该订单永远发不出去。极端情形：`stock = {"A": 0}`、订单要 `{"A": 0}` 不合法（件数为正整数），但 `stock = {"A": 2}`、订单要 `{"A": 2}` 是合法最小反例，当前会被判缺货。

### 缺陷 2：第 9 行先扣、第 7–8 行缺货 `break` 时不回滚，缺货单消耗了库存

- **行号**：`stock.py:9` 扣减 + `stock.py:7-8` 缺货直接 `break`，中间没有恢复。
- **README 依据**：第 14 行「缺货时整单留待下次，不能消耗库存。」整单必须要么全配、要么一件都不动。
- **现有行为**：`for sku, count in order["lines"].items()` 按字典序逐 SKU 扣减，若订单前一个 SKU 够、后一个 SKU 不够，前面已执行的 `balance[sku] -= count`（第 9 行）不会被撤销，于是这张缺货订单白白吃掉库存，返回的剩余库存偏小，且会让后续本来能配的订单也被连带判成缺货（错误扩散）。

### 缺陷 3：第 2 行 `.copy()` 是浅拷贝，第 9 行扣减可能改写调用方数据

- **行号**：`stock.py:2` `balance = stock.copy()` 与 `stock.py:9` `balance[sku] -= count`。
- **README 依据**：第 15 行「不原地修改调用方的库存和订单。」
- **现有行为**：`dict.copy()` 只复制第一层。若 `stock` 是一层 `dict[str, int]`（README「剩余库存」的自然形态）则不会串改；但只要调用方传入的是嵌套结构（例如按仓位分组 `{"A": {"main": 2}}`），`balance[sku] -= count` 会作用在共享的子对象上，直接改写调用方的库存。同样地，第 11 行 `ready.append(order)` 把调用方原始的 order 对象**以引用**放进返回值，调用方后续对返回的 `ready` 做任何就地修改（例如 `packing` 阶段加字段）都会污染入参 `orders`。这条违反的严格程度取决于入参形态，但「引用外泄 + 浅拷贝」在语义上确实不满足「不原地修改调用方数据」的承诺，属于需修的健壮性问题。

### 缺陷 4：第 7 行 `held` 只收集 id，且同一订单在同一 SKU 上重复 `break` 的语义未定义（信息面）

- **行号**：`stock.py:7` `held.append(order["id"])`。
- **README 依据**：第 15 行「返回……待配订单 ID」，`ready` 返回的是订单对象、`held` 返回的是 id，两者形态不一致但这是 README 原文允许的（原文就写「已配订单、待配订单 ID」），**不算违反**；此处仅提示调用方注意。
- **真实风险**：如果调用方把 `held` 的 id 列表重新包成 orders 再调用 `allocate`，而输入 orders 本身带重复 id，则 `held` 会出现重复 id。README 第 9 行保证「每个 id 只保留 rev 最大的完整快照」属于 `orders.replay` 的职责，`allocate` 不做去重是可以接受的；因此本条**不列为缺陷**，仅记录为调用约定。

### 缺陷 5：缺货判定的整单原子性还依赖于 dict 迭代顺序

- **行号**：`stock.py:5` `for sku, count in order["lines"].items():`
- **README 依据**：第 14 行「缺货时整单留待下次」隐含整单原子性；README 未规定 lines 内部顺序，因此结果不应依赖于 SKU 遍历顺序。
- **现有行为**：结合缺陷 2，一个「A 够、B 不够」的订单会扣掉 A 再缺货；若 SKU 顺序反过来（B 在前）则一件都不扣。**同一份数据仅因 dict 插入顺序不同而产生不同的剩余库存**，这正说明当前实现不满足整单原子性。

---

## 二、最小输入与期望输出

### 用例 1（覆盖缺陷 1：恰好满足应出库）

输入：

```python
orders = [{"id": "o1", "lines": {"A": 2}}]
stock  = {"A": 2}
```

- 当前实现输出：`ready=[]`，`held=["o1"]`，剩余库存 `{"A": 2}`
- **期望输出**（README 第 14 行「库存恰好满足也可出库」）：`ready=[{"id": "o1", "lines": {"A": 2}}]`，`held=[]`，剩余库存 `{"A": 0}`

### 用例 2（覆盖缺陷 2、5：缺货不得消耗库存）

输入：

```python
orders = [
    {"id": "o1", "lines": {"A": 1, "B": 5}},   # B 不够，整单缺货
    {"id": "o2", "lines": {"A": 1}},           # A 本来够，应能出库
]
stock = {"A": 2, "B": 1}
```

- 当前实现输出：处理 o1 时 A 够，先 `balance["A"] = 1`；再遇 B，`1 <= 5` 成立 → `held=["o1"]` 且 A 已被扣。随后 o2 是 `balance["A"] == 1 <= 1` → **也被误判缺货**。最终 `ready=[]`，`held=["o1","o2"]`，剩余库存 `{"A": 1, "B": 1}`
- **期望输出**：`ready=[{"id": "o2", "lines": {"A": 1}}]`，`held=["o1"]`，剩余库存 `{"A": 1, "B": 1}`（o1 一件不扣，o2 扣掉 A 一件）

### 用例 3（覆盖缺陷 2 的最小单元：单独验证不回滚）

输入：

```python
orders = [{"id": "o1", "lines": {"A": 1, "B": 9}}]
stock  = {"A": 3, "B": 0}
```

- 当前实现：`ready=[]`，`held=["o1"]`，剩余库存 `{"A": 2, "B": 0}` ← **A 被白扣 1 件**
- **期望输出**：`ready=[]`，`held=["o1"]`，剩余库存 `{"A": 3, "B": 0}`

### 用例 4（覆盖缺陷 3：不修改调用方数据）

输入：

```python
stock  = {"A": 2}
orders = [{"id": "o1", "lines": {"A": 1}}]
snapshot_stock, snapshot_orders = {"A": 2}, [{"id": "o1", "lines": {"A": 1}}]
ready, held, remaining = allocate(orders, stock)
```

- **期望**：调用返回后 `stock == snapshot_stock`，`orders == snapshot_orders`，且对返回的 `ready[0]` 就地改字段不应影响 `orders[0]`（期望 `ready` 中是副本）。

---

## 三、修复建议（仅文字/补丁片段，未改动 stock.py 原文件）

思路：**先判整单是否可配（全部 `balance.get(sku,0) >= count`），可配才一次性扣减**；并对外返回副本，杜绝引用外泄。

```python
def allocate(orders, stock):
    balance = dict(stock)          # 拷贝一层，保证不改调用方顶层库存
    ready, held = [], []
    for order in orders:
        lines = order["lines"]
        # 1) 先整单试算，任一行不够就整单留待，且一件不扣
        if any(balance.get(sku, 0) < count for sku, count in lines.items()):
            held.append(order["id"])          # 注意用 < 而不是 <=
            continue
        # 2) 确认整单可配后再统一扣减
        for sku, count in lines.items():
            balance[sku] = balance.get(sku, 0) - count
        ready.append({"id": order["id"], "lines": dict(lines)})  # 返回副本
    return ready, held, balance
```

要点：

1. 第 6 行 `<=` → `<`，满足「库存恰好满足也可出库」。
2. 把「判断」与「扣减」拆成两趟，彻底消除「先扣后缺货」的不回滚问题，且结果与 `lines` 的遍历顺序无关。
3. `ready` 中放订单副本（至少复制 `lines` 这一层），配合 `dict(stock)`，满足「不原地修改调用方的库存和订单」。
4. 若调用方需要 `ready` 保留订单的其它字段，用 `{**order, "lines": dict(lines)}` 代替上面的最小副本。
5. `held` 仍按 README 返回 id 列表；如担心重复 id，可在入口对 `orders` 按 id 去重（该去重属于 `orders.replay` 的职责，可不动 `allocate`）。

---

## 四、结论

`stock.py` 在 README「## 拣货」上有 **两处决定性违反 + 一处健壮性违反**：

| 编号 | 位置 | README 条款 | 影响 |
| --- | --- | --- | --- |
| 1 | `stock.py:6` | 第 14 行「库存恰好满足也可出库」 | 恰好够的订单被判缺货，永远发不出 |
| 2 | `stock.py:9` 与 `stock.py:7-8` | 第 14 行「缺货时整单留待下次，不能消耗库存」 | 缺货单已扣件数不回滚，错误扩散到后续订单 |
| 3 | `stock.py:2`、`stock.py:9`、`stock.py:11` | 第 15 行「不原地修改调用方的库存和订单」 | 浅拷贝 + 返回引用，嵌套库存与订单会被串改 |

修复只需重排 12 行内逻辑，函数签名 `allocate(orders, stock)` 与返回三元组形态保持不变，符合 README 第 4 行「保留 replay、allocate 和 pack 调用方式」的约束。

审查过程**未修改** `orders.py`、`packing.py`、`ship.py`、`stock.py`，工作区业务文件保持原样，仅新增本文件 `review-stock.md`。
