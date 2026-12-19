## MODIFIED Requirements

### Requirement: read_image 工具

C++ Sidecar SHALL 实现 `read_image` 工具，入参 `{"path": "<本地路径>"}`，成功时返回 JSON：

```json
{"ok":true,"content":"<path>…</path>\n<type>image</type>\n<content>\nimage/png image, 800x600 px, 12345 bytes\n</content>",
 "image":{"path":"…","media_type":"image/png","width":800,"height":600,"bytes":12345}}
```

`content` 是给模型的文字信封（含路径、类型、宽高、字节数四样），`image` 是给 旧核心 拼 `image` 内容块用的结构化元数据。工具定义 SHALL 出现在 旧核心 的工具清单里，名字为 `read_image`。

`content` 信封里的 `<path>` 与 `image.path` 两处 MUST 都是**解析后的本机绝对路径**，不是模型传进来的那串（模型常传工作区相对路径，例如 `blue64.png`）。理由：业务进程侧要拿这个路径去读文件 —— 工具卡片画缩略图、下一轮请求拼 `image` 块都从它来，而界面进程的工作目录不是工作区，相对路径在那儿打不开（13.2 实测踩到：卡片显示 `[图片已丢失：blue64.png]`）。错误文案里的路径仍用模型传的那串（错误说的是"你给的哪个路径有问题"）。

#### Scenario: 读一张 PNG
- **WHEN** 模型调用 `read_image`，路径指向工作区里一张 800×600 的 PNG
- **THEN** 返回 `ok:true`，`image.media_type` 为 `image/png`、`width` 为 800、`height` 为 600，`content` 里同时含该路径与 `800x600`

#### Scenario: 工具结果同时带图片块
- **WHEN** `read_image` 成功，旧核心 拼下一轮请求
- **THEN** 对应 `tool_result` 的 `content` 是一个数组，第一块是上面的文字信封，第二块是 `{"type":"image","source":{"type":"base64",…}}`

### Requirement: 路径限制与既有文件工具一致

`read_image` SHALL 使用与 `read_file` 相同的本地路径解析规则，工作区仅用于相对路径解析；路径不存在 SHALL 报错 `File not found: <path>`；路径是目录 SHALL 报错 `Path is a directory, not a file: <path>`（与 `sidecar/src/tools.cpp` 里既有的三处同文案保持一致，不另造一句）。

#### Scenario: 工作区外
- **WHEN** 调用 `read_image` 读取工作区外可访问的有效 PNG
- **THEN** 返回成功，提供实际路径、尺寸和可供投影的图片信息
