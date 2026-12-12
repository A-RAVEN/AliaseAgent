## MODIFIED Requirements

### Requirement: Real build error surfaced and classified

开发脚本 SHALL 保留失败步骤的实际工具输出，指出缺失前置，非零退出时停止后续步骤。

#### Scenario: 工具链或编译失败
- **WHEN** 缺少 Cargo、VCPKG_ROOT、rg 或编译命令失败
- **THEN** 可区分缺件与构建错误，保留命令或依赖名，不启动旧产物

### Requirement: Consistent sidecar build (no cross-configuration overwrite)

开发入口 SHALL 直接构建指定配置的 sidecar，将相同输出目录的依赖作为一组原子切换。发布目录 MUST NOT 跟随开发指针。

#### Scenario: 切换 DLL
- **WHEN** 新版本的 DLL 和依赖全部就绪
- **THEN** 开发入口读取新内容目录，旧目录和发布包保持原样

### Requirement: Build output verification before launch

开发构建 SHALL 依次检查核心、CLI、原生库、Web 构建。桌面入口还须校验壳与 WebView2 加载器。

#### Scenario: 开发产物不全
- **WHEN** 其中一个关键步骤失败
- **THEN** 失败中止，不使用其他安装目录或旧 SDK 补件

### Requirement: Smoke test exercises the freshly built library

开发脚本 SHALL 在切换版本前以本次部署目录解析 sidecar 与网关导出，测试不得退回项目根遗留 DLL。

#### Scenario: 当前库缺失导出
- **WHEN** 开发 DLL 缺少必需的网关入口或依赖
- **THEN** 脚本报错，不更新当前指针

### Requirement: 壳构建与既有构建流程互不影响

壳脚本 SHALL 可单独构建，开发入口复用同一脚本。开发输出不入库且 MUST NOT 写入已发布目录。

#### Scenario: 只构建开发版
- **WHEN** 运行 `run.bat -BuildOnly`
- **THEN** 开发壳和其余依赖齐备，未启动窗口或后台核心

## REMOVED Requirements

### Requirement: Build failure self-heal
**Reason**: 旧 native-assets 钩子及缓存已随 Flutter 工程退役。
**Migration**: 使用 Cargo 和 CMake 直接构建，保留具体工具报错，不自动清空编译产物。
