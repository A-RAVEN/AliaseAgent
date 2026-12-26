# asan-build

[全测说明](../README.md) · [规格目录](../specs.md)。禁止额外采集对话数据。以下为用例合同，旧版或在途合同不授权执行与当前规则冲突的操作。

### S-5902f5a4733fd4d3.d6e85c18724bb249 ASan enabled via CMake flag

**ASan CMake option** · 主规格

- **WHEN** CMake is configured with `-DENABLE_ASAN=ON`
- **THEN** the `sidecar_tests` target is compiled with `/fsanitize=address` (MSVC) or `-fsanitize=address` (GCC/Clang)
- **AND** the `sidecar` shared library target is NOT compiled with sanitizer flags

### S-f2b4cdc155ac7530.e6e24a0cb300f0c7 ASan disabled by default

**ASan CMake option** · 主规格

- **WHEN** CMake is configured without `-DENABLE_ASAN`
- **THEN** no sanitizer flags are applied to any target

### S-bc36343e42f71228.e58973c19273cf10 ASan sidecar_tests runs without external DLL

**ASan runtime static linking** · 主规格

- **WHEN** `sidecar_tests` is built with ASan enabled
- **THEN** the executable runs without requiring any ASan DLL in PATH

### S-9f2b863534911a57.37f1741d99f98988 libcurl compiled with ASan

**ASan vcpkg triplet** · 主规格

- **WHEN** vcpkg installs libcurl using the `x64-windows-asan-static` triplet
- **THEN** libcurl is compiled with `/fsanitize=address` and links with the static ASan runtime

### S-90287d5d36e79273.f36f5ae40a228de0 rebuild with --asan

**Rebuild script ASan parameter** · 主规格

- **WHEN** `rebuild_sidecar.bat Debug --asan` is executed
- **THEN** sidecar is built with ASan enabled for the test target
- **AND** only the Debug build type accepts the `--asan` flag

### S-5d18b47cf25d7943.94e3c57dbbf55ca3 sidecar.dll is not ASan-instrumented

**ASan scope limited to sidecar_tests** · 主规格

- **WHEN** ASan build is enabled
- **THEN** `sidecar.dll` loads successfully in the 旧界面框架 process without shadow memory conflicts
