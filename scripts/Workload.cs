// Isolated M0/M1/M2/M3/M4. Work is identical in both admission orders.
// Gate fixed before trials: 4/5 lower p95, >=10% beyond repeats, <=3% time regression, no errors.
using System;
using System.Diagnostics;
using System.Threading;
using System.IO;
using System.Runtime.InteropServices;
using System.Collections.Generic;
using System.Linq;
using System.Windows.Forms;
using System.Globalization;
using System.Security.Cryptography;
class Workload:NativeWindow{
 const int ping=0x8033;
 static IntPtr target;
 static ManualResetEvent ready=new ManualResetEvent(false);
 [DllImport("user32.dll")]static extern IntPtr SendMessageTimeout(IntPtr w,int msg,IntPtr wp,IntPtr lp,int flags,uint timeout,out IntPtr result);
 protected override void WndProc(ref Message m){
 if(m.Msg==ping){m.Result=m.WParam;return;}base.WndProc(ref m);
 }
 static void Loop(){
 var window=new Workload();
 window.CreateHandle(new CreateParams{Parent=new IntPtr(-3)});
 target=window.Handle;ready.Set();Application.Run();GC.KeepAlive(window);
 }
 static string root;
 static int passes=10;
 static int pair=-1;
 static double Ms(long ticks){return ticks*1000.0/Stopwatch.Frequency;}
 static string Unit(int index,string file){
 var buf=new byte[1048576];
 uint x=(uint)(index+1729);
 for(int pass=0;pass<passes;pass++){
 for(int i=0;i<buf.Length;i++){x^=x<<13;x^=x>>17;x^=x<<5;buf[i]=(byte)x;}
 }
 using(var f=new FileStream(file,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None,4096,FileOptions.DeleteOnClose)){
 f.Write(buf,0,65536);f.Position=0;
 using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(f)).Replace("-","");
 }
 }
 static void Trial(StreamWriter output,int round,int n,bool spaced,int seq){
 var values=new string[n];var offsets=new double[n];var ends=new double[n];
 var delay=new List<double>();
 var go=new ManualResetEvent(false);
 var gate=new Semaphore(2,2);
 var ts=new Thread[n];var sw=new Stopwatch();
 for(int j=0;j<n;j++){
 int id=j;
 ts[j]=new Thread(()=>{
 go.WaitOne();
 if(spaced){var wait=15*id-(int)sw.ElapsedMilliseconds;if(wait>0)Thread.Sleep(wait);}
 gate.WaitOne();
 try{
 offsets[id]=sw.Elapsed.TotalMilliseconds;
 values[id]=Unit(id,Path.Combine(root,Guid.NewGuid().ToString("N")+".bin"));
 ends[id]=sw.Elapsed.TotalMilliseconds;
 }finally{gate.Release();}
 });
 ts[j].IsBackground=true;ts[j].Start();
 }
 sw.Start();go.Set();
 do{
 long now=Stopwatch.GetTimestamp();IntPtr result;
 if(SendMessageTimeout(target,ping,new IntPtr(now),IntPtr.Zero,2,1500,out result)==IntPtr.Zero||result.ToInt64()!=now)throw new Exception("message");
 delay.Add(Ms(Stopwatch.GetTimestamp()-now));Thread.Sleep(1);
 if(sw.ElapsedMilliseconds>5000)throw new Exception("budget");
 }while(ts.Any(t=>t.IsAlive));
 foreach(var t in ts)t.Join();
 gate.Dispose();go.Dispose();
 if(values.Any(v=>String.IsNullOrEmpty(v)))throw new Exception("missing");
 delay.Sort();
 output.WriteLine("{0},{1},{2},{3},{4:F3},{5},{6:F4},{7},{8},{9},{10}",round,n,seq,(spaced||(pair>=0&&(round+seq)%2!=0))?"B":"A",ends.Max(),delay.Count,delay[(int)Math.Ceiling(delay.Count*0.95)-1],String.Join(" ",values),String.Join(" ",offsets.Select(x=>x.ToString("F2"))),String.Join(" ",ends.Select(x=>x.ToString("F2"))),String.Join(" ",delay.Select(x=>x.ToString("F4"))));output.Flush();
 Thread.Sleep(60);
 }
 static int Main(string[] args){
 Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
 if(Environment.ProcessorCount<8)return 2;
 if(args.Length==2&&args[0]=="pair"){
 if(!int.TryParse(args[1],out pair)||pair<0||pair>=15)return 2;
 }else if(args.Length!=1||!new[]{"M0","M1","Mdev1","M2","M3","M4","M4long"}.Contains(args[0]))return 2;
 string cwd=Directory.GetCurrentDirectory();
 if(!cwd.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||new DriveInfo("C").AvailableFreeSpace<10737418240L)return 3;
 root=Path.Combine(cwd,"evidence","probe-"+Guid.NewGuid().ToString("N"));
 Directory.CreateDirectory(root);
 if(args[0]!="M4")passes=60;
 var t=new Thread(Loop){IsBackground=true};t.Start();if(!ready.WaitOne(5000))return 4;
 using(var file=new StreamWriter(new FileStream(Path.Combine(root,args[0]+".csv"),FileMode.CreateNew))){
 file.WriteLine("round,count,order,mode,ms,n,p95,hashes,offsets,ends,events");
 Trial(file,-1,3,false,0);
 if(pair>=0){
 foreach(int n in new[]{1,3,5,6})Trial(file,pair/3,n,false,pair%3);
 }else if(args[0].StartsWith("M4")){
 foreach(int n in new[]{1,3,5,6})for(int r=0;r<5;r++)for(int k=0;k<3;k++)Trial(file,r,n,(r+k)%2!=0,k);
 }else{
 for(int r=0;r<5;r++)foreach(int n in new[]{1,3,5,6})Trial(file,r,n,false,0);
 }
 }
 return 0;
 }
}
