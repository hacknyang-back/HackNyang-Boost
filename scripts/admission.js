// node scripts/admission.js evidence/m7-... AB
// A failed or aborted arm is never a fast completion or a missing row.
'use strict';
const fs=require('fs'),path=require('path'),crypto=require('crypto'),assert=require('assert/strict');
const sha=b=>crypto.createHash('sha256').update(b).digest('hex').toUpperCase();
function reference(label){
 const b=Buffer.alloc(4+4096*8);b.write(label);
 for(let i=0;i<4096;i++)b.writeBigUInt64LE(BigInt(i*3),4+i*8);
 return b;
}
function expectedWork(){
 const h=crypto.createHash('sha256'),buf=Buffer.alloc(1048576,41);
 for(let i=0;i<128;i++)h.update(buf).update(buf.subarray(0,4096));
 return h.digest('hex').toUpperCase();
}
const number=x=>{assert.match(x,/^\d+(\.\d+)?$/);return +x};
const quantile=(a,p)=>a.length?a.slice().sort((a,b)=>a-b)[Math.ceil(a.length*p)-1]:null;
const med=a=>a.length?(quantile(a,.5)+quantile(a,(Math.floor(a.length/2)+1)/a.length))/2:null;
const p95=a=>quantile(a,.95);
function parse(line,id,probe){
 const x=line.trim().split(',');
 assert.equal(x.length,15);assert.equal(x[0],id);assert.equal(x[1],id[1]);
 const [,,state,delay,run,total,tail,result,work,queue,ui,before,after,more,observed]=x;
 assert(['ok','failed','blocked','expired','cancelled'].includes(state));
 assert.equal(work,probe);
 const samples=s=>s?s.split(' ').map(number):[];
 const q=samples(queue),m=samples(ui),t=samples(more);
 assert.equal(q.length,128);assert.equal(m.length,128);assert.equal(t.length,number(tail));
 assert.match(before,/^[A-F0-9]{64}$/);assert(number(observed)>0);
 const launched=state==='ok'||state==='failed';
 if(launched){
   assert.equal(number(delay)+number(run),number(total));
   if(state==='ok'){
     assert.equal(result,sha(reference('next')));assert.notEqual(before,after);
     assert.match(after,/^[A-F0-9]{64}$/);
     assert(number(run)>0);
   }
 }else{
   assert.equal(delay+run+total+result,'');assert.equal(before,after);
   if(state==='expired')assert(number(observed)>=119900);
 }
 return {id,mode:id[1],state,wait:launched?+delay:null,run:launched?+run:null,total:launched?+total:null,
         reply:p95(q),message:p95(m),session:p95(m.concat(t)),q,m,observed:+observed,after};
}
function summarize(rows){
 const arms={};
 for(const mode of ['A','B']){
   const all=rows.filter(r=>r.mode===mode),ok=all.filter(r=>r.state==='ok');
   const rate=s=>all.filter(r=>r.state===s).length/all.length;
   const avg=k=>med(ok.map(r=>r[k]));
   arms[mode]={approved:all.length,ok:ok.length,expired:rate('expired'),cancelled:rate('cancelled'),blocked:rate('blocked'),failed:rate('failed'),
     wait:avg('wait'),run:avg('run'),total:avg('total'),burstP95:p95(all.flatMap(r=>r.q)),messageP95:p95(all.flatMap(r=>r.m)),
     tailInclusiveMedianP95:med(all.map(r=>r.session))};
 }
 const pairs=rows.filter(r=>r.mode==='A').map(a=>[a,rows.find(b=>b.id===a.id[0]+'B')]).filter(p=>p.every(r=>r.state==='ok'));
 const d=k=>pairs.map(([a,b])=>+(b[k]-a[k]).toFixed(5));
 const wins=k=>d(k).filter(n=>n<0).length;
 return {arms,pairs:pairs.length,rawIdentical:pairs.filter(([a,b])=>a.after===b.after).length,
   lower:{total:wins('total'),run:wins('run'),reply:wins('reply'),message:wins('message')},
   both:pairs.filter(([a,b])=>b.total<a.total&&b.reply<a.reply).length,
   pairedMedianDelta:{total:med(d('total')),reply:med(d('reply')),message:med(d('message'))}};
}
function audit(dir,order){
 assert(['pilot','AB','BA'].includes(order));
 const rounds=order==='pilot'?1:6,probe=expectedWork(),rows=[],manifest=crypto.createHash('sha256');
 const sequence=Array.from({length:rounds},(_,r)=>Array.from((r%2===0)===(order!=='BA')?'AB':'BA',mode=>r+mode)).flat();
 const folders=fs.readdirSync(dir).filter(x=>/^\d+[AB]$/.test(x));assert.deepEqual(folders.sort(),sequence.slice().sort());
 let previous=-1;
 for(const id of sequence){
   const d=path.join(dir,id),file=path.join(d,'trial.csv'),bytes=fs.readFileSync(file);
   const stamp=fs.statSync(file).mtimeMs;assert(stamp>previous);previous=stamp;
   const a=parse(bytes.toString(),id,probe);manifest.update(bytes);
   assert.deepEqual(fs.readFileSync(path.join(d,'baseline','result.bin')),reference('base'));
   if(a.state==='ok'){
     assert.deepEqual(fs.readFileSync(path.join(d,'result.bin')),reference('next'));
     assert.equal(sha(fs.readFileSync(path.join(d,'fixture.exe'))),a.after);
   }
   rows.push(a);
 }
 console.log(JSON.stringify({order,manifest:manifest.digest('hex'),...summarize(rows)},null,2));
}
if(require.main===module)audit(process.argv[2],process.argv[3]);
module.exports={parse,summarize,reference};
