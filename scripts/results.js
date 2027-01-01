const fs=require('fs'),crypto=require('crypto');
const med=a=>{let s=a.slice().sort((a,b)=>a-b);return (s[Math.floor((s.length-1)/2)]+s[Math.floor(s.length/2)])/2}
const samples=[]
for(const d of fs.readdirSync('evidence').filter(d=>d.startsWith("probe-"))){
for(const name of fs.readdirSync('evidence/'+d).filter(n=>n.endsWith('.csv'))){
 const data=fs.readFileSync('evidence/'+d+'/'+name);
 console.log(name,crypto.createHash("sha256").update(data).digest("hex"));
 for(const s of data.toString().trim().split(/\r?\n/).slice(1)){
 const [r,n,k,m,time,events,p95,hashes,start,end,all]=s.split(',');
 if(+r<0)continue;
 const hashesArr=hashes.split(" ");
 if(![1,3,5,6].includes(+n)||+time<=0||+events<1||all.split(" ").length!==+events||all.split(" ").some(x=>!Number.isFinite(+x)))throw Error("invalid sample");
 if(hashesArr.length!==+n||hashesArr.some((x,i)=>!x||!samples.every(v=>(v.set==="M4")!==(name==="M4.csv")||v.n<=i||x===v.hashes[i])))throw Error("bad output")
 samples.push({set:name.split('.')[0],n:+n,r:+r,k:+k,m,time:+time,events:+events,p:+p95,hashes:hashesArr,all:all.split(" ").map(Number)})
 }
}}
for(const set of new Set(samples.map(a=>a.set)))for(const n of [1,3,5,6]){
 let rows=samples.filter(x=>x.set===set&&x.n===n).sort((a,b)=>a.r-b.r||a.k-b.k);
 const triple=set.startsWith("M4")||set==="pair";
 const expected=triple?15:5;
 if(rows.length!==expected||rows.some((x,i)=>x.r!==(triple?Math.floor(i/3):i)||x.k!==(triple?i%3:0)||x.m!==(triple&&(x.r+x.k)%2?"B":"A")))throw Error("missing, duplicate or out of order condition "+set+" "+n);
 for(const m of ['A','B']){
 const a=rows.filter(x=>x.m===m);
 if(!a.length)continue
 const raw=a.flatMap(x=>x.all).sort((a,b)=>a-b)
 console.log(set,n,m,a.length,"ms",med(a.map(x=>x.time)).toFixed(2),"events",raw.length,"p95",raw[Math.ceil(raw.length*.95)-1],"times",a.map(x=>x.time.toFixed(1)).join("/"))
 }
 if(!set.startsWith("M4")&&set!=="pair")continue;
 for(const field of ["p","time"]){
 let pairs=Array.from({length:5},(_,r)=>["A","B"].map(m=>med(rows.filter(x=>x.m===m&&x.r===r).map(x=>x[field]))))
 console.log(field,pairs.filter(([a,b])=>a>b).length,"/5",pairs)
 }
}