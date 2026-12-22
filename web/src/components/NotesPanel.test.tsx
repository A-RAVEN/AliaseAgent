// @vitest-environment jsdom
import {it,expect,vi,afterEach} from 'vitest';
import {cleanup,render,fireEvent} from '@testing-library/react';
import type {CoreClient} from '../protocol';
import {NotesPanel} from './NotesPanel';
afterEach(cleanup);
it('音符定位与可回退校正，只有指定版本导出',async()=>{
 const seek=vi.fn();
 const request=vi.fn(async(m:string,p:{edits:{midi:number}[]})=>m==='music.notes'?{startMs:0,endMs:2000,version:'a',score:{notes:[{startMs:750,endMs:1120,midi:p.edits[0]?.midi??60,original:60}],harmony:[]}}:{});
 const view=render(<NotesPanel id="a" client={{request} as unknown as CoreClient} seek={seek}/>);
 fireEvent.click(view.getByText('查看音符'));fireEvent.click(await view.findByText('C4'));
 expect(seek).toHaveBeenCalledWith(750,0);
 fireEvent.click(view.getByText('升半音'));
 await view.findByText('C♯4');fireEvent.click(view.getByText('导出 MIDI'));
 expect(request).toHaveBeenCalledWith('music.midi',expect.objectContaining({edits:[{index:0,midi:61}]}));
 fireEvent.click(view.getByText('撤销校正'));await view.findByText('C4');
});it('两侧独立选轨，对照乐句显示真实音高、相对音程和音级',async()=>{
 const notes=[60,64].map((midi,i)=>({midi,original:midi,startMs:i*500,endMs:i*500+420}));
 const request=vi.fn(async(m:string)=>m==='audio.inspect'?{tracks:[{track:0},{track:1}],durationMs:2000}:m==='music.notes'?{startMs:0,endMs:1000,version:'a',score:{notes,harmony:[{startMs:0,pitch:[1],chordCandidates:[],keyCandidates:[]}]},other:{score:{notes:notes.map(n=>({...n,midi:n.midi+2}))}},comparison:{match:{index:0,otherIndex:0,count:2,semitones:2},intervals:[4],otherIntervals:[4]}}:{});
 const view=render(<NotesPanel id="a" client={{request} as unknown as CoreClient} seek={vi.fn()} command={{target:'video',id:'a',action:'notes',otherId:'b',otherTrack:1}}/>);
 await view.findByText(/对照 D4/);view.getByText(/音程 4 \/ 4/);view.getByText(/音级相对强度 C 100/);
 expect(request).toHaveBeenCalledWith('music.notes',expect.objectContaining({track:0,otherTrack:1}));
 fireEvent.click(view.getByText(/对照 D4/));
 expect(request).toHaveBeenCalledWith('audio.preview',expect.objectContaining({audioId:'b',track:1,startMs:0,endMs:420}));
});
