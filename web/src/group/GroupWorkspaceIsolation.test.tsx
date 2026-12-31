// @vitest-environment jsdom
// Vitest `include` 仅匹配 `src/**/*.test.ts(x)`；完整组件用例固定在 `web/test/`，这里只做入口导入并显式切换 jsdom 环境，确保只运行一次。
import '../../test/GroupWorkspaceIsolation.test';
