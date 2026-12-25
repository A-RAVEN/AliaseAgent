// @vitest-environment jsdom
import {it,expect,vi,afterEach} from 'vitest';
import {cleanup,render,fireEvent} from '@testing-library/react';
import type {CoreClient} from '../protocol';
import {NotesPanel} from './NotesPanel';
afterEach(cleanup);
it.each([[0,1],[1,undefined]] as const)('两侧独立选轨或继承左轨 %i / %s，显示真实音高、相对音程和音级',async(track,otherTrack)=>{
 const notes=[60,64].map((midi,i)=>({midi,original:midi,startMs:i*500,endMs:i*500+420}));
 const request=vi.fn(async(m:string)=>m==='audio.inspect'?{tracks:[{track:0},{track:1}],durationMs:2000}:m==='music.notes'?{startMs:0,endMs:1000,version:'a',score:{notes,harmony:[{startMs:0,pitch:[1],chordCandidates:[],keyCandidates:[]}]},other:{score:{notes:notes.map(n=>({...n,midi:n.midi+2}))}},comparison:{match:{index:0,otherIndex:0,count:2,semitones:2},intervals:[4],otherIntervals:[4]}}:{});
 const view=render(<NotesPanel id="a" client={{request} as unknown as CoreClient} command={{target:'video',id:'a',action:'notes',otherId:'b',track,otherTrack}}/>);
 await view.findByText(/对照 D4/);view.getByText(/音程 4 \/ 4/);view.getByText(/音级相对强度 C 100/);
 expect(request).toHaveBeenCalledWith('music.notes',expect.objectContaining({track,otherTrack:1}));
 fireEvent.click(view.getByText(/对照 D4/));
 expect(request).toHaveBeenCalledWith('audio.preview',expect.objectContaining({audioId:'b',track:1,startMs:0,endMs:420}));
});
