## ADDED Requirements

### Requirement: Windows 文件工具保留 Unicode 路径
文件工具 SHALL 以 UTF-8 传递路径并使用支持 Unicode 的系统文件路径，工作区及文件名中的中文能够在列目录、搜索、读取、写入和编辑之间原样往返，保留原有工作区边界。

#### Scenario: 中文工作区与嵌套文件
- **WHEN** 在中文工作区中创建“资料/笔记.txt”，用 list_dir、glob_file 和 grep_file 获得该文件的路径，再将其传给 read_file 和 edit_file
- **THEN** 每一步均识别同一实际文件，读回修改后的内容，越界相对路径仍被拒绝
