# tool-execution-tests

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-7a150141788bc5cc.dfde4db4934b5c39 Valid directory

**set_workspace configures the workspace root** · 主规格

- **WHEN** set_workspace is called on a context with an existing directory path
- **THEN** it returns empty string ""
- **AND** that context's workspace is set to the canonical path

### S-40fdbad424233b6a.d93a986b59e40f07 Empty path

**set_workspace configures the workspace root** · 主规格

- **WHEN** set_workspace is called on a context with an empty string
- **THEN** it returns "Workspace path is empty"
- **AND** that context's workspace is cleared

### S-1d8cbe101683164d.1e15e2bc300bdf34 Invalid path

**set_workspace configures the workspace root** · 主规格

- **WHEN** set_workspace is called with a path that cannot be canonicalized
- **THEN** it returns "Invalid workspace path: <path>"
- **AND** that context's workspace is cleared

### S-e74550095e2c3597.16adb7e3cbd3d550 Path is not a directory

**set_workspace configures the workspace root** · 主规格

- **WHEN** set_workspace is called with a path to a file
- **THEN** it returns "Workspace is not a directory: <path>"
- **AND** that context's workspace is cleared

### S-ac388bb2e054dfb1.bae27b4890002b68 Read existing text file

**read_file returns file content** · 主规格

- **WHEN** read_file is called with a path to an existing text file within the workspace
- **THEN** returns JSON with ok:true and the file content as string in the "content" field

### S-d9a3092c72247381.9670d94d43b36bd5 Read empty file

**read_file returns file content** · 主规格

- **WHEN** read_file is called with a path to an empty file
- **THEN** returns `{"ok":true,"content":""}`

### S-bc2659521dad2d3c.7d24ba8274b44999 File does not exist

**read_file handles file not found** · 主规格

- **WHEN** read_file is called with a non-existent path
- **THEN** returns JSON with ok:false and error "File not found: <path>"

### S-5953336daf629b1d.1e409e10a656f789 Relative path to a sibling directory

**read_file handles path outside workspace** · 主规格

- **WHEN** read_file is called with a path containing ".." that escapes the workspace
- **THEN** returns a successful result for the accessible test target

### S-5f592cff796438c8.6f5f43cfb2ffa9a3 Binary file

**read_file handles binary files** · 主规格

- **WHEN** read_file is called with a path to a binary file (null bytes or >30% non-printable characters)
- **THEN** returns JSON with ok:false and error "Cannot read binary file"

### S-14835858b63dcfac.8f8347940e99e631 Path is a directory

**read_file handles path-is-directory** · 主规格

- **WHEN** read_file is called with a path to a directory
- **THEN** returns JSON with ok:false and error "Path is a directory, not a file: <path>"

### S-859435c9e015f8c9.b8e03bd47d5dc621 No workspace set

**read_file handles no workspace set** · 主规格

- **WHEN** read_file is called with a relative path on a context whose workspace is empty
- **THEN** returns JSON with ok:false and error "No workspace set"

### S-51ec620a6919d4b0.c74813d179d6ab1f Cannot resolve path *(best-effort)*

**read_file handles unresolvable path** · 主规格

- **WHEN** read_file is called with a path that canonical() cannot resolve (workspace is set)
- **THEN** returns JSON with ok:false and error "Cannot resolve path: <path>"
- **NOTE**: Platform-dependent. Unix: `realpath()` fails for non-existent paths under a valid workspace; Windows: `GetFullPathNameA` succeeds for most inputs. Test is best-effort — skip with `WARN` if platform cannot trigger.

### S-c3660ebfdf7339b2.3deaf13ad0840b2b List directory with files and subdirs

**list_dir returns directory entries** · 主规格

- **WHEN** list_dir is called on a directory containing files and subdirectories
- **THEN** returns `{"ok":true,"content":"[{\"name\":\"...\",\"type\":\"file\"},{\"name\":\"...\",\"type\":\"directory\"}]"}` where the array is a JSON-escaped string

### S-257f9f894c8a0316.7892923cbe7a3094 List empty directory

**list_dir returns directory entries** · 主规格

- **WHEN** list_dir is called on an empty directory (only . and ..)
- **THEN** returns `{"ok":true,"content":"[]"}`

### S-8fe4335318af61f0.2c3600d84c72f6d4 Directory not found

**list_dir handles not found and not-a-directory** · 主规格

- **WHEN** list_dir is called with a non-existent path
- **THEN** returns JSON with ok:false and error "Directory not found: <path>"

### S-77378387c08a13e2.cd7bb0574fd7d450 Path is a file

**list_dir handles not found and not-a-directory** · 主规格

- **WHEN** list_dir is called on a file path
- **THEN** returns JSON with ok:false and error "Not a directory: <path>"

### S-34622de97d74dc3c.4e869ccd0b74d859 Relative path to a sibling directory

**list_dir handles access denied** · 主规格

- **WHEN** list_dir is called with a path containing ".." that escapes the workspace
- **THEN** returns a successful result for the accessible test target

### S-cfbd03fb26f80378.23164211afcc7917 Cannot read directory (permissions) *(best-effort)*

**list_dir handles cannot-read and no-workspace** · 主规格

- **WHEN** list_dir is called on a directory that passes path_exists/is_dir but cannot be opened (OS-level permissions)
- **THEN** returns JSON with ok:false and error "Cannot read directory: <path>"
- **NOTE**: Requires OS-level permission restriction (e.g., ACLs on Windows, chmod on Unix). Best-effort — skip with `WARN` if test environment cannot set up the precondition.

### S-f2388e20b6225c6c.96e0acef6d247a5d No workspace set

**list_dir handles cannot-read and no-workspace** · 主规格

- **WHEN** list_dir is called with a relative path on a context whose workspace is empty
- **THEN** returns JSON with ok:false and error "No workspace set"

### S-a9318ef942f30730.89f1444e9102259f Cannot resolve path *(best-effort)*

**list_dir handles cannot-read and no-workspace** · 主规格

- **WHEN** list_dir is called with a path that canonical() cannot resolve (workspace is set)
- **THEN** returns JSON with ok:false and error "Cannot resolve path: <path>"
- **NOTE**: Same platform constraints as `read_file` Cannot resolve path — best-effort.

### S-24b6c58544117f53.939590b52192b4ba 构建失败的头一条错误可见

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 执行一条先打印 500 行日志、再在头部第 2 行打出 `error C2065` 的命令
- **THEN** 结果里 SHALL 能看到那条 `error C2065`（因为它落在头部 1000 字符内），且 SHALL 给出 spill 引用

### S-96d48a6c5e70c08a.c5481fad5b403269 尾部也在

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 同一条命令的最后一行是 `Build FAILED.`
- **THEN** 结果里 SHALL 也能看到 `Build FAILED.`（落在尾部 1000 字符内）

### S-4611f891617e3d77.63bdc2056d61ba33 长结果分页时引用仍可见

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 单流预览长度设为 4000，拼好的正文超过 8000 字符
- **THEN** 结果尾部 SHALL 仍含 spill 引用与省略量，且 `read_spill` 能按该引用读回文件里的任意合法区间；引用之后是否还有超时/退出码行不影响判定

### S-a6d5e88814b81760.f72bffdf9f128fc6 超时或非零退出码之后引用仍在尾部

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 一条命令超时或退出码非零，结果里因此追加了 `[timed out …]` 或 `[exit code: …]`
- **THEN** spill 引用与省略量 SHALL 仍位于尾部可见区域，SHALL NOT 因为「不再最后一行」丢失

### S-0651827c1438377c.35ec5cda8c26a1b5 两条流同时超限时各给一个引用

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 一条命令的 stdout 与 stderr 都远超预览阈值
- **THEN** 两条流的截断字段 SHALL 都为真，且 SHALL 各给一个引用；两个引用 SHALL 指向**不同**文件，两个文件 SHALL 各自等于该条流的完整输出字节数

### S-db9dc71ec8ec3b8b.70637dc8c14dca72 另一个上下文不能读这份引用

**run_command 的结果头尾都留，且引用可读** · 主规格

- **WHEN** 甲产生一份 spill 文件后，用乙的句柄调用 `read_spill` 读取甲返回的绝对路径引用
- **THEN** 结果 SHALL 是 `ok:false`，且错误 SHALL 指出引用不属于乙的上下文，SHALL NOT 返回甲文件内容
