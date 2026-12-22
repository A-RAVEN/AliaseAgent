// @vitest-environment jsdom
import {it,expect,vi,afterEach} from 'vitest';
import {cleanup,render,fireEvent,waitFor} from '@testing-library/react';
import {MusicPanel,phase,musicState} from './MusicPanel';
import type {CoreClient} from '../protocol';

afterEach(()=>{cleanup();vi.restoreAllMocks()});
it('切换保留乐句位置，匹配仅衰减试听，循环按实际结束事件计数',async()=>{
  expect(phase(1000,4000,8000)).toBe(2000);
  const play=vi.spyOn(HTMLMediaElement.prototype,'play').mockResolvedValue(undefined);
  vi.spyOn(URL,'createObjectURL').mockReturnValueOnce('blob:one').mockReturnValueOnce('blob:two');
  vi.spyOn(URL,'revokeObjectURL').mockImplementation(()=>{});
  const music={intervalMs:500,levels:{rmsDb:-12},regions:[],repeatedCandidates:[],onsetsMs:[],loop:{waveJump:0,tailPeak:0}};
  const report={startMs:0,endMs:4000,music,audioId:'vid_a',other:{startMs:4000,endMs:12000,music:{...music,levels:{rmsDb:-18}},audioId:'vid_b'},comparison:{original:{pitchDistance:.2},aligned:{matchGainDb:[-6,0]}}};
  const request=vi.fn(async(m:string,p:{startMs:number;endMs:number})=>m==='music.compare'?report:{wav:'YQ==',startMs:p.startMs,endMs:p.endMs});
  const view=render(<MusicPanel id="vid_a" client={{request} as unknown as CoreClient} command={{target:'video',id:'vid_a',otherId:'vid_b',action:'music'}}/>);
  await view.findByText('切到 B');
  const a=view.container.querySelector('video')!;
  fireEvent.click(view.getByRole('checkbox'));
  expect(a.volume).toBeCloseTo(.501,2);
  a.currentTime=1;
  fireEvent.click(view.getByText('切到 B'));
  fireEvent.loadedMetadata(a);
  await waitFor(()=>expect(musicState('vid_a')).toMatchObject({sourceId:'vid_b',timeMs:2000,rangeStartMs:4000,rangeEndMs:12000}));
  expect(request).toHaveBeenCalledWith('audio.preview',expect.objectContaining({audioId:'vid_b',startMs:4000,endMs:12000}));
  expect(a.volume).toBe(1);
  fireEvent.click(view.getByText('循环两遍'));
  expect(musicState('vid_a')?.loops).toBe(0);
  fireEvent.ended(a);fireEvent.ended(a);
  expect(musicState('vid_a')?.loops).toBe(2);
  expect(play).toHaveBeenCalledTimes(2);
  expect(report.music.levels.rmsDb).toBe(-12);
  fireEvent.click(view.getByText('精读选段'));
  await waitFor(()=>expect(request).toHaveBeenCalledWith('music.compare',expect.objectContaining({startMs:0,endMs:4000,otherStartMs:4000,otherEndMs:12000})));
})