// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';
import { afterEach, expect, it, vi } from 'vitest';
import { Wizard } from './Wizard';
import type { CoreClient } from '../protocol';

afterEach(()=>{cleanup();vi.unstubAllGlobals()});
it.each([375,1260])('首启 %i 像素，旧探测不覆盖新地址，目录选择尊重手动冲突',async width=>{
  vi.stubGlobal('innerWidth',width);
  let finish:(data:unknown)=>void=()=>{};
  const request=vi.fn(async(method:string)=>method==='template.list'?{defaultTools:[]}:
    new Promise(resolve=>{finish=resolve}));
  render(<Wizard client={{request} as unknown as CoreClient} onDone={()=>{}}/>);
  const input=screen.getByTestId('wizard-base-url');
  fireEvent.change(input,{target:{value:'https://a.test'}});
  fireEvent.change(screen.getByTestId('wizard-api-key'),{target:{value:'dummy'}});
  fireEvent.click(screen.getByTestId('wizard-next'));
  fireEvent.change(input,{target:{value:'https://b.test'}});
  await act(async()=>finish({ok:true,entries:[{id:'old'}]}));
  expect(screen.queryByTestId('wizard-model-select')).toBeNull();
  fireEvent.click(screen.getByTestId('wizard-next'));
  await act(async()=>finish({ok:true,entries:[{id:'image',modalities:{input:['text','image']}},{id:'other'},{id:'text',modalities:{input:['text']}}]}));
  const select = await screen.findByTestId('wizard-model-select');
  const image=screen.getByTestId('wizard-include-image') as HTMLInputElement;
  expect(image.checked).toBe(true);
  fireEvent.change(select,{target:{value:'other'}});
  expect(image.checked).toBe(false);
  fireEvent.click(image);
  fireEvent.change(select,{target:{value:'text'}});
  expect(image.checked).toBe(true);
  fireEvent.click(screen.getByText('改用目录设置'));
  expect(image.checked).toBe(false);
  fireEvent.click(screen.getByTestId('wizard-start'));
  expect((screen.getByTestId('wizard-back') as HTMLButtonElement).disabled).toBe(true);
  expect((select as HTMLSelectElement).disabled).toBe(true);
  expect(image.disabled).toBe(true);
  fireEvent.click(screen.getByTestId('wizard-start'));
  expect(request.mock.calls.filter(call=>call[0]==='config.save')).toHaveLength(1);
  await act(async()=>finish({}));
  expect(request.mock.calls.filter(call=>call[0]==='template.save')).toHaveLength(1);
  await act(async()=>finish({}));
});
