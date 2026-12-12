import assert from 'node:assert/strict';
import path from 'node:path';
import fs from 'node:fs';

const [before,after] = process.argv.slice(2).map(root=>
  JSON.parse(fs.readFileSync(path.join(root,'stage4-checkpoint.json'),'utf8')));
assert.equal(before.operation,'baseline');
assert.equal(after.operation,'candidate');
assert.notEqual(before.groupId,after.groupId);
assert.equal(before.published,0);
assert(after.published>0);
const inputs = run=>Object.values(run.turns).map(({idx,textHash,triggerSeq,completed})=>({idx,textHash,triggerSeq,completed}));
assert.deepEqual(inputs(after),inputs(before));
assert.equal(Object.keys(after.turns).length,8);
assert(Object.values(after.turns).every(t=>t.completed));
assert.deepEqual(after.rows,before.rows);
assert.equal(after.rows.length,18);
for (const run of [before,after]) {
  assert(run.launches.every(row=>row.exit===0&&row.portReleased));
  for (const idx of [0,1]) {
    assert(run.responses.some(r=>r.type==='action' && r.idx===idx && r.turn>=7 && r.own));
    assert.equal(run.rows.filter(n=>n.idx===idx && n.level===2 && n.self).length,3);
  }
}
console.log(JSON.stringify({
  input:inputs(before), rows:after.rows, sameSummaryTextAndCoverage:true,
  runs:[before,after].map(({build,groupId,members,turns,launches,published,responses,rollback})=>({
    build,groupId,members,clientSendIds:Object.values(turns).map(t=>t.clientSendId),
    launches,published,actions:responses.filter(r=>r.type==='action'),rollback:rollback??false,
  })),
},null,2));
