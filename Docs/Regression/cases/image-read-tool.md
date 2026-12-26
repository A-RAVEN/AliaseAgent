# image-read-tool

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-ac9cbb252cb980a8.98baab7e1669b3cc 读一张 PNG

**read_image 工具** · 主规格

- **WHEN** 模型调用 `read_image`，路径指向工作区里一张 800×600 的 PNG
- **THEN** 返回 `ok:true`，`image.media_type` 为 `image/png`、`width` 为 800、`height` 为 600，`content` 里同时含该路径与 `800x600`

### S-aa89fd02d6a0be11.6cbc8da94422edc3 工具结果同时带图片块

**read_image 工具** · 主规格

- **WHEN** `read_image` 成功，旧核心 拼下一轮请求
- **THEN** 对应 `tool_result` 的 `content` 是一个数组，第一块是上面的文字信封，第二块是 `{"type":"image","source":{"type":"base64",…}}`

### S-6ad55db2c7a486ab.6caa942b4d676423 扩展名撒谎

**格式按文件内容判定** · 主规格

- **WHEN** 一个实际是 JPEG 的文件被命名成 `a.png`，调用 `read_image`
- **THEN** 返回 `ok:false`，错误文本为 `Image type mismatch: a.png`

### S-312a509958e6bd98.10a72e9ef627e614 不是图片的扩展名

**格式按文件内容判定** · 主规格

- **WHEN** 调用 `read_image` 读 `notes.txt`
- **THEN** 返回 `ok:false`，错误文本以 `Not an image: notes.txt` 开头

### S-08c2c33ddf915bd7.138bc770b9503786 工作区外

**路径限制与既有文件工具一致** · 主规格

- **WHEN** 调用 `read_image` 读取工作区外可访问的有效 PNG
- **THEN** 返回成功，提供实际路径、尺寸和可供投影的图片信息

### S-3a9a60b8e386092c.04b6fbf7b92910d7 超过 32 MiB

**图片上限前置检查** · 主规格

- **WHEN** 读一张 40 MiB 的 PNG
- **THEN** 返回 `ok:false`，错误文本含 `Image too large:` 与 `33554432`

### S-0231e3038d4a9570.9ae185312b786b1d 单边超过 8192

**图片上限前置检查** · 主规格

- **WHEN** 读一张 9000×100 的 PNG
- **THEN** 返回 `ok:false`，错误文本含 `Image dimension too large:` 与 `8192`

### S-d7b2239e112aacb6.27b4ec3520a02e42 纯文本模型调用 read_image

**模型未声明图片输入时 read_image 直接失败** · 主规格

- **WHEN** `input_modalities` 缺省（只有 `text`）时模型调用 `read_image`
- **THEN** 工具卡片状态为 Error，错误文本含 `does not declare image input`，且 sidecar 的 `read_image` 未被调用
