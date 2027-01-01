// node scripts/increment.js evidence/increment-...
const fs=require('fs'),crypto=require('crypto'),path=require('path');
const data=fs.readFileSync(path.join(process.argv[2],"values.csv"));
const rows=data.toString().trim().split(/\r?\n/).slice(1).map(line=>line.split(","));
const verify=b=>{if(!b)throw Error("Incomplete or invalid run")};
const expected=crypto.createHash("sha256");
for(let i=0;i<96;i++)expected.update(Buffer.alloc(1048576,41));
const hash=expected.digest("hex");
verify(rows.length===26);
const med=a=>{a=a.slice().sort((a,b)=>a-b);return (a[(a.length-1)>>1]+a[a.length>>1])/2};
const p95=a=>a.slice().sort((a,b)=>a-b)[Math.ceil(.95*a.length)-1];
for(let i=0;i<rows.length;i++){
 const x=rows[i],r=Math.floor((i-1)/5),n=(i-1)%5;
 verify(x.length===19&&+x[0]===r&&+x[1]===(i?n:0)&&x[2]===(i?"ABCDE"[(n+r)%5]:"A"));
 verify(x[3]==="0"&&x[4]==="37"&&x[18].replace(/-/g,"").toLowerCase()===hash);
 for(let j=5;j<=14;j++){x[j]=+x[j];verify(Number.isFinite(x[j])&&x[j]>=0)}
 for(let j=15;j<=17;j++){x[j]=x[j].split(" ").map(Number);verify(x[j].length&&x[j].every(v=>Number.isFinite(v)&&v>=0))}
 verify(x[17].length===12&&x[15].length===x[16].length&&x[7]>0&&x[9]>0&&x[9]<=512&&x[13]<256&&x[14]>0);
}
const groups=Array.from("ABCDE",letter=>rows.slice(1).filter(x=>x[2]===letter));
console.log(crypto.createHash("sha256").update(data).digest("hex"));
for(const g of groups){
 console.log(g[0][2],g.map(x=>x[7]).join("/"),"build/s",1000/med(g.map(x=>x[7])),"events",g.flatMap(x=>x[15]).length);
 console.log(["delay","build","total","cpu","commit","read","write","helperCpu","helperPeak","html","dispatch","layout","lookup"].map((name,i)=>{
  const j=i+5,per=x=>j>=15?p95(x[j]):x[j];
  const value=j>=15?p95(g.flatMap(x=>x[j])):med(g.map(per));
  return name+"="+value.toFixed(4)+"("+g.filter((x,k)=>per(x)<per(groups[0][k])).length+")";
 }).join(" "));
}