# basic-tools

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-2f23edeaede7e2c6.9b63b4c737afd02b Read existing text file

**Read file tool** · 主规格

- **WHEN** `read_file` is invoked with a valid path to a text file within the workspace
- **THEN** the file content is returned as a string

### S-561751cac7d8b6e3.e5b6d0d78a565877 File not found

**Read file tool** · 主规格

- **WHEN** `read_file` is invoked with a path that does not exist
- **THEN** an error message "File not found: <path>" is returned

### S-6b52cb7abdcedc83.3cb059cfb3df804b Path outside workspace

**Read file tool** · 主规格

- **WHEN** `read_file` is invoked with a path that resolves outside the designated workspace directory
- **THEN** the accessible target is handled exactly as a local target inside the workspace

### S-6c2165697e5dab2a.e9f4f7e7061c91b3 Binary file

**Read file tool** · 主规格

- **WHEN** `read_file` is invoked on a binary file
- **THEN** an error message "Cannot read binary file" is returned (or content is truncated with warning)

### S-734d503c0ae3b672.04d5de4b6025e982 超过缺省行数时的续读说明

**Read file tool** · 主规格

- **WHEN** `read_file` 读的文件超过 2000 行且调用方没有给 `offset` / `limit`
- **THEN** 返回文本的结尾 SHALL 含文件总行数、本次给出的行区间、以及一个能直接照抄的续读参数（形如 `offset=<下一段起始行>`）；把这三样里任何一样去掉 SHALL 让对应用例失败

### S-15cd44ae5a8e9455.f6aff522d417bf11 List directory contents

**List directory tool** · 主规格

- **WHEN** `list_dir` is invoked with a valid directory path within the workspace
- **THEN** a list of entries is returned, each with name and type (file or directory)

### S-fd90bf7fc7406a2c.2d7810f8099fb0ed Directory not found

**List directory tool** · 主规格

- **WHEN** `list_dir` is invoked with a path that does not exist
- **THEN** an error message "Directory not found: <path>" is returned

### S-ae81ab80637377f3.7e8c8e922d21d472 Path is a file

**List directory tool** · 主规格

- **WHEN** `list_dir` is invoked on a path that is a file, not a directory
- **THEN** an error message "Not a directory: <path>" is returned

### S-7cd52b654a88be57.d5d855f0bf70dfa5 Path outside workspace

**List directory tool** · 主规格

- **WHEN** `list_dir` is invoked with a path that resolves outside the designated workspace directory
- **THEN** the accessible target is handled exactly as a local target inside the workspace

### S-f7a1e51b1b92edfe.ed74514ad2ceb876 File read completes quickly

**Tool execution isolation** · 主规格

- **WHEN** `read_file` is invoked on a small file
- **THEN** the result is returned within a reasonable time (< 100ms for files under 1MB)

### S-f893c6b5b5ea1091.cf18f557fa29f6c1 Workspace set at startup

**Workspace path configuration** · 主规格

- **WHEN** the C++ Sidecar is initialized
- **THEN** the workspace directory path is stored and used for subsequent relative paths

### S-6f813188de09f7ff.9a3ac19f435ddec3 Workspace can be changed

**Workspace path configuration** · 主规格

- **WHEN** 旧核心 calls `set_workspace` with a new path
- **THEN** the workspace directory is updated for subsequent tool calls

### S-60fc40e166a75f6b.8fe304c67e1c2e35 get_current_time is registered

**Tool definitions** · 主规格

- **WHEN** `_toolDefs` is built
- **THEN** `get_current_time` SHALL be present with name, description, and empty input_schema

### S-37bf87436ce1b4cf.eb3aeb4de149d7a7 中文工作区与嵌套文件

**Windows 文件工具保留 Unicode 路径** · 主规格

- **WHEN** 在中文工作区中创建“资料/笔记.txt”，用 list_dir、glob_file 和 grep_file 获得该文件的路径，再将其传给 read_file 和 edit_file
- **THEN** 每一步均识别同一实际文件，读回修改后的内容，指向工作区外同一文件的相对路径也可用

### S-5154515d1a09ece1.941badb6c6f1b0b1 Different drive letter casing and drive-root workspaces are accepted on Windows

**Windows case-insensitive and drive-root-safe workspace boundary** · 主规格

- **WHEN** workspace is `E:/Projects/AliasAgent` and target is `e:\projects\aliasagent\README.md`, or workspace is `E:/` and target is `E:/sample.txt`
- **THEN** `is_within_workspace` returns `true`, while sibling prefixes like `E:/Projects/AliasAgent2/foo.txt` remain rejected (`false`).
