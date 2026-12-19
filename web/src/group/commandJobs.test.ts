import {expect,it} from 'vitest';
import {memberPrivateSegments, mergeMemberToolEvent} from './memberPrivate';
import type {Message} from '../protocol';

it('进度属于原成员，运行时回执结束活动，迟到的进度不能回退终态', () => {
  const event = {sessionId:'g',groupId:'g',memberId:'m',type:'command.progress',
    data:{runId:'r',id:'c',toolName:'run_command',status:'executing',result:'输出中'}};
  const live = mergeMemberToolEvent({},event);
  expect(Object.values(live)[0].tool.result).toBe('输出中');
  const messages = [{id:'call',author:'m',content:'',seq:1,toolCalls:[{...event.data,jobId:'j'}]},
    {id:'job-settled-j',author:'m',seq:2,content:'[运行时通知 job-settled] {"job_id":"j","kind":"job-settled","status":"done","exit_code":0}\n已结束'}] as unknown as Message[];
  const segments = memberPrivateSegments(messages,'g',Object.values(live),[]);
  expect(segments.flatMap(row=>row.tools)[0].status).toBe('done');
});
