const assert=require('assert/strict'),{parse,summarize,reference}=require('./admission.js');
const hash=require('crypto').createHash('sha256').update(reference('next')).digest('hex').toUpperCase();
const burst=Array(128).fill('0.100').join(' ');
function test(id,state){
 const built=['failed','ok'].includes(state);
 return [id,id[1],state,built?10:'',built?30:'',built?40:'',1,state==='ok'?hash:'','probe',burst,burst,'A'.repeat(64),(built?'B':'A').repeat(64),'5',120002];
}
const read=x=>parse(x.join(','),x[0],'probe');
const rows=['ok','expired','cancelled','blocked','failed'].flatMap((state,r)=>[read(test(r+'A','ok')),read(test(r+'B',state))]);
const s=summarize(rows);
assert.equal(s.pairs,1);assert.equal(s.arms.B.approved,5);
for(const k of ['expired','cancelled','blocked','failed'])assert.equal(s.arms.B[k],.2);
assert.equal(s.arms.B.total,40);
for(const [i,value] of [[5,41],[7,'stale'],[8,'invalid'],[10,'1'],[12,'A'.repeat(64)]]){
 const x=test('0B','ok');x[i]=value;assert.throws(()=>read(x));
}
const expired=test('0B','expired');expired[14]=500;assert.throws(()=>read(expired));
console.log('M7 denominators, timeout, stale output, sample count and timing checks passed');
