// One directory from Research.exe per comparison. Always retain failures.
const fs=require('fs'),crypto=require('crypto'),path=require('path');
function median(a){a=a.slice().sort((a,b)=>a-b);return (a[(a.length-1)>>1]+a[a.length>>1])/2}
function p95(a){return a.slice().sort((a,b)=>a-b)[Math.ceil(.95*a.length)-1]}
function events(s){return s?s.split(" ").map(Number):[]}
function check(x){if(!x)throw Error("invalid or incomplete comparison")}
for(const dir of process.argv.slice(2)){
 const scan=fs.existsSync(path.join(dir,"scan.csv"));
 const raw=fs.readFileSync(path.join(dir,scan?"scan.csv":"values.csv"));
 const rows=raw.toString().trim().split(/\r?\n/).slice(1).map(line=>{
  const cols=line.split(",");
  if(scan){
   const [r,k,c,ms,cpu,ram,read,write,a]=cols;
   check(cols.length===9&&+ms>0&&+ram>0&&+ram<=64&&a.length&&[cpu,read,write,...events(a)].every(v=>Number.isFinite(+v)&&+v>=0));
   return {mode:"scan",r:+r,k:+k,c,ms:+ms,rate:4096000/ms,cpu:+cpu,ram:+ram,read:+read,write:+write,dispatch:events(a),draw:[],queue:[],id:"4096"};
  }
  const [mode,r,k,c,ms,rate,cpu,ram,read,write,a,d,q,id]=cols;
  const item={mode,r:+r,k:+k,c,ms:+ms,rate:+rate,cpu:+cpu,ram:+ram,read:+read,write:+write,dispatch:events(a),draw:events(d),queue:events(q),id};
  check(item.dispatch.length&&item.dispatch.length===item.draw.length&&item.queue.length===(mode==="build"?0:72));
  check(item.ms>0&&item.rate>0&&item.ram>0&&item.ram<=256&&[item.cpu,item.read,item.write,...item.dispatch,...item.draw,...item.queue].every(x=>Number.isFinite(x)&&x>=0));
  return item;
 });
 check(rows.length===18&&rows.every((x,i)=>x.id&&x.id===rows[0].id&&x.mode===rows[0].mode&&x.r===Math.floor(i/3)-1&&x.k===i%3&&x.c===((x.r+x.k)%2?"B":"A")));
 console.log(rows[0].mode,crypto.createHash("sha256").update(raw).digest("hex"));
 const valid=rows.slice(3);
 for(const key of ["ms","rate","cpu","ram","read","write","dispatch","draw","queue"]){
  if(Array.isArray(valid[0][key])&&!valid[0][key].length)continue;
  const array=Array.isArray(valid[0][key]);
  const each=x=>array?p95(x[key]):x[key];
  const group=(c,r)=>valid.filter(x=>x.c===c&&(r==null||x.r===r));
  function summary(c){
   const samples=group(c).flatMap(x=>x[key]),ordered=group(c).map(each);
   return [(array?p95:median)(samples),samples.length,Math.min(...ordered),Math.max(...ordered)].map(n=>+n.toFixed(4)).join("/");
  }
  const wins=Array.from({length:5},(_,r)=>median(group("B",r).map(each))<median(group("A",r).map(each))).filter(Boolean).length;
  console.log(key,summary("A"),summary("B"),"B lower",wins);
 }
 console.log("times",valid.map(x=>x.ms.toFixed(1)).join("/"));
}
