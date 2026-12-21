import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';
import { compile } from 'tailwindcss';
import { expect, it } from 'vitest';

// Test the generated cascade, including the shorthand on the prompt footer.
it('群协作、模板编辑器和预览沿用既有布局，提示库页脚留出安全区', async () => {
  const read = (path: string) => readFileSync(new URL(path, import.meta.url), 'utf8');
  const require = createRequire(import.meta.url);
  const compiler = await compile(read('./index.css'), {
    loadStylesheet: async id => {
      const path = require.resolve(id + '/index.css');
      return { path, base: '', content: readFileSync(path, 'utf8') };
    },
  });
  const rows = [
    ['components/ContextRing', 'grid-cols-context-stats', 'grid-template-columns', 'auto 1fr'],
    ['components/PromptLibrary', 'pb-prompt-safe', 'padding-bottom', 'max(12px, env(safe-area-inset-bottom))'],
    ['components/Video', 'z-video-preview', 'z-index', '200'],
    ['components/Video', 'max-h-video-preview', 'max-height', '80vh'],
    ['group/GroupEditors', 'h-group-create', 'height', '90dvh'],
    ['group/GroupEditors', 'w-group-create', 'width', 'min(95vw, 48rem)'],
    ['group/GroupLinks', 'max-h-group-links', 'max-height', '38vh'],
  ];
  const css = compiler.build(['p-3', ...rows.map(([, utility]) => utility)]);
  for (const [file, utility, property, value] of rows) {
    expect(read('./' + file + '.tsx')).toContain(utility);
    const rule = css.split('.' + utility + ' {')[1]?.split('}')[0];
    const token = rule?.split(property + ': var(')[1]?.split(')')[0];
    expect(token, utility).toBeTruthy();
    expect(css).toContain(token + ': ' + value + ';');
  }
  expect(css.indexOf('.p-3 {')).toBeGreaterThan(-1);
  expect(css.indexOf('.pb-prompt-safe {')).toBeGreaterThan(css.indexOf('.p-3 {'));
});
