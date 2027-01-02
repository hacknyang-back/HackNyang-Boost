// Build with CompilePair.cs, /main:Research. Run only through Desk.exe.
using System;
using System.IO;
using System.Text;
using System.Linq;
using System.Diagnostics;
using System.Drawing;
using System.Threading;
using System.Collections.Generic;
using System.Globalization;
using System.Windows.Forms;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

partial class Research : Form {
 public static Action BrowserTick=null;
 public static WaitHandle Started(){return ready;}
 const int Ping=0x8127;
 [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h,int m,IntPtr w,IntPtr l,int flags,uint ms,out IntPtr result);
 [DllImport("kernel32.dll")] static extern bool GetProcessIoCounters(IntPtr p,[Out]long[] data);
 static readonly ManualResetEvent ready=new ManualResetEvent(false);
 static IntPtr window;
 static long dispatch,paint;
 static bool armed;
 protected override bool ShowWithoutActivation {get{return true;}}
 protected override void OnShown(EventArgs e){base.OnShown(e);window=Handle;ready.Set();}
 protected override void OnPaint(PaintEventArgs e){
   base.OnPaint(e);
   e.Graphics.FillRectangle(Brushes.DarkSlateGray,0,0,160,64);
   e.Graphics.DrawString("Boost test",SystemFonts.DefaultFont,Brushes.White,6,10);
   e.Graphics.Flush(System.Drawing.Drawing2D.FlushIntention.Sync);
   if(armed)Interlocked.Exchange(ref paint,Stopwatch.GetTimestamp());
 }
 protected override void WndProc(ref Message m){
   if(m.Msg!=Ping){base.WndProc(ref m);return;}
   Interlocked.Exchange(ref dispatch,Stopwatch.GetTimestamp());
   if(BrowserTick!=null)BrowserTick();
   armed=true;Invalidate();Update();armed=false;
   m.Result=m.WParam;
 }
 static double Ms(long t){return t*1000.0/Stopwatch.Frequency;}
 static string Values(List<double> a){return String.Join(" ",a.Select(x=>x.ToString("F5")));}
 public class Probe:IDisposable{
   public List<double> arrival=new List<double>(),draw=new List<double>();
   volatile bool failed,stop;Thread thread;
   public Probe(){
    thread=new Thread(()=>{
     while(!stop){
      long t=Stopwatch.GetTimestamp();IntPtr reply;
      if(SendMessageTimeout(window,Ping,(IntPtr)t,IntPtr.Zero,2,2000,out reply)==IntPtr.Zero||reply.ToInt64()!=t){failed=true;return;}
      long a=Interlocked.Read(ref dispatch),b=Interlocked.Read(ref paint);
      if(a<t||b<a){failed=true;return;}
      arrival.Add(Ms(a-t));draw.Add(Ms(b-t));Thread.Sleep(5);
     }
    });thread.IsBackground=true;thread.Start();
   }
   public void Dispose(){stop=true;if(!thread.Join(3000)||failed||draw.Count==0)throw new Exception("paint sample");}
 }
 static string root,source,cargo;
 static StreamWriter output;
 static string expected;
 static long[] Io(Process p){var data=new long[6];if(!GetProcessIoCounters(p.Handle,data))throw new Exception("I/O");return data;}
 static void Row(string mode,int r,int k,bool b,double ms,int units,double cpu,double mib,long read,long written,Probe p,List<double> waits,string result){
    output.WriteLine("{0},{1},{2},{3},{4:F4},{5:F3},{6:F3},{7:F3},{8},{9},{10},{11},{12},{13}",
     mode,r,k,b?"B":"A",ms,units*1000.0/ms,cpu,mib,read,written,Values(p.arrival),Values(p.draw),Values(waits),result);output.Flush();
 }
 static void Write(string file,string text){using(var f=new StreamWriter(new FileStream(file,FileMode.CreateNew)))f.Write(text);}
 static void Prepare(){
   foreach(var name in new[]{"one","two","verify"}){
    string dir=Path.Combine(root,name);Directory.CreateDirectory(dir);
    string toml="[package]\nname=\""+name+"\"\nversion=\"0.1.0\"\nedition=\"2024\"\n";
    if(name=="verify"){
      toml+="[[bin]]\nname=\"verify\"\npath=\"main.rs\"\n[dependencies]\none={path=\"../one\"}\ntwo={path=\"../two\"}\n";
      Write(Path.Combine(dir,"main.rs"),"fn main(){let mut b=one::ledger::Book::default(); for i in 1..=6{b.add((i,1),\"x\",2,[Some(i as f64);5]);}assert_eq!(b.ranks[0].len(),5);assert_eq!(b.groups[2].n,6);assert_eq!(two::diagnose::windows(&[12.,13.]),vec![(2,18)]);assert_eq!(two::model::delta(3,5),Ok(2));}");
    }else{
      toml+="[lib]\npath=\"lib.rs\"\n";
      var mods=name=="one"?new[]{"ledger"}:new[]{"ledger","model","diagnose"};
      foreach(var m in mods)File.Copy(Path.Combine(source,m+".rs"),Path.Combine(dir,m+".rs"));
      Write(Path.Combine(dir,"lib.rs"),String.Join("\n",mods.Select(x=>"pub mod "+x+";")));
    }
    Write(Path.Combine(dir,"Cargo.toml"),toml);
   }
   Write(Path.Combine(root,"Cargo.toml"),"[workspace]\nresolver=\"3\"\nmembers=[\"one\",\"two\",\"verify\"]\n[profile.release]\ncodegen-units=1\n");
   if(CompilePair.Run(cargo,"generate-lockfile --offline",root)!=0)throw new Exception("lock");
 }
 static void Build(int round,int seq,bool serial){
   string target="trial-"+round+"-"+seq;
   var probe=new Probe();var sw=Stopwatch.StartNew();
   int status=CompilePair.Run(cargo,"build --release --offline --locked --jobs "+(serial?1:2)+" --target-dir "+target,root);
   sw.Stop();probe.Dispose();
   if(status!=0)throw new Exception("build "+status);
   var a=CompilePair.Stats;double peak=CompilePair.Peak;
   if(CompilePair.Run(Path.Combine(root,target,@"release\verify.exe"),"",root)!=0)throw new Exception("functional output");
   Row("build",round,seq,serial,sw.Elapsed.TotalMilliseconds,1,(a[0]+a[1])/10000.0,peak,a[9],a[10],probe,new List<double>(),"ok");
 }
 // Six independent indexing requests. Each bulk read and its short lookup
 // are enqueued together on the same worker. No omitted or speculative work.
 static void Batch(string mode,int round,int seq,bool test){
   int workers=mode=="workers"&&!test?1:2;
   int chunk=mode=="io"&&!test?4096:65536;
   bool early=mode=="slice"&&test;
   const int passes=12;
   var hashes=new string[6];var delays=new double[6*passes];var ends=new long[6];
   var files=new FileStream[6];var ts=new Thread[workers];
   var start=new ManualResetEvent(false);var data=new byte[65536];new Random(349).NextBytes(data);
   try{
    for(int i=0;i<6;i++){
     var f=new FileStream(Path.Combine(root,Guid.NewGuid().ToString("N")),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None,4096,FileOptions.DeleteOnClose);
     files[i]=f;data[0]=(byte)i;for(int j=0;j<48;j++)f.Write(data,0,data.Length);f.Flush();f.Position=0;
    }
    var sw=new Stopwatch();
    for(int j=0;j<workers;j++){
     int worker=j;
     ts[j]=new Thread(()=>{
      var buf=new byte[65536];start.WaitOne();
      for(int i=worker;i<6;i+=workers){
       if(mode=="start"&&test){int delay=15*i-(int)sw.ElapsedMilliseconds;if(delay>0)Thread.Sleep(delay);}
       var f=files[i];long length=0;
       using(var sha=SHA256.Create()){
        for(int pass=0;pass<passes;pass++){
         f.Position=0;int lookup=-1;
         long admitted=Stopwatch.GetTimestamp();int got;
        while((got=f.Read(buf,0,chunk))>0){
         length+=got;sha.TransformBlock(buf,0,got,buf,0);
         if(early&&lookup<0){long old=f.Position;f.Position=0;lookup=f.ReadByte();f.Position=old;delays[i*passes+pass]=Ms(Stopwatch.GetTimestamp()-admitted);}
        }
        if(!early){f.Position=0;lookup=f.ReadByte();delays[i*passes+pass]=Ms(Stopwatch.GetTimestamp()-admitted);}
        if(lookup!=i)throw new Exception("lookup");
        }
        sha.TransformFinalBlock(new byte[0],0,0);
        if(length!=3145728*passes)throw new Exception("missing work");
        hashes[i]=BitConverter.ToString(sha.Hash).Replace("-","");
        ends[i]=sw.ElapsedTicks;
       }
      }
     });ts[j].IsBackground=true;ts[j].Start();
    }
    using(var proc=Process.GetCurrentProcess()){
     var probe=new Probe();proc.Refresh();double peak=proc.PrivateMemorySize64;
     long[] before=Io(proc);var cpu=proc.TotalProcessorTime;
     sw.Start();start.Set();
     while(ts.Any(t=>t.IsAlive)){
       if(sw.ElapsedMilliseconds>8000||peak>220*1048576)throw new Exception("budget");
       Thread.Sleep(5);proc.Refresh();peak=Math.Max(peak,proc.PrivateMemorySize64);
     }
     sw.Stop();var after=Io(proc);double cost=(proc.TotalProcessorTime-cpu).TotalMilliseconds;probe.Dispose();
     string digest=String.Join(" ",hashes);
     if(expected==null)expected=digest;
     if(expected!=digest||hashes.Any(x=>x==null))throw new Exception("changed result");
     Row(mode,round,seq,test,Ms(ends.Max()),6,cost,peak/1048576,after[3]-before[3],after[4]-before[4],probe,delays.ToList(),digest);
    }
   }finally{start.Dispose();foreach(var f in files)if(f!=null)f.Dispose();}
 }
 static int Main(string[] args){
  try{
   Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
   if(args.Length!=1||!new[]{"build","workers","start","io","slice"}.Contains(args[0])||Environment.ProcessorCount<8||IntPtr.Size!=8)return 2;
   var here=Directory.GetCurrentDirectory();
   if(!here.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||new DriveInfo("C").AvailableFreeSpace<10737418240L)return 3;
   var evidence=Path.Combine(here,"evidence");
   for(var parent=new DirectoryInfo(evidence);parent!=null;parent=parent.Parent)if((parent.Attributes&FileAttributes.ReparsePoint)!=0)return 4;
   source=Path.Combine(evidence,"verified02","src");
   cargo=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),@".cargo\bin\cargo.exe");
   root=Path.Combine(evidence,"research-"+args[0]+"-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
   Environment.SetEnvironmentVariable("CARGO_TARGET_DIR",null);
   var ui=new Thread(()=>Application.Run(new Research(){Width=200,Height=120,ShowInTaskbar=false,Text="Boost probe"}));
   ui.SetApartmentState(ApartmentState.STA);ui.IsBackground=true;ui.Start();if(!ready.WaitOne(5000))return 6;
   if(args[0]=="build")Prepare();
   using(output=new StreamWriter(new FileStream(Path.Combine(root,"values.csv"),FileMode.CreateNew))){
    output.WriteLine("mode,r,k,condition,ms,throughput,cpu_ms,private_mib,read_b,write_b,dispatch,draw,queue,result");
    for(int round=-1;round<5;round++)for(int seq=0;seq<3;seq++){
     Thread.Sleep(250);
     if(new DriveInfo("C").AvailableFreeSpace<10737418240L)return 8;
     bool test=(round+seq)%2!=0;
     if(args[0]=="build")Build(round,seq,test);else Batch(args[0],round,seq,test);
    }
   }
   return 0;
  }catch(Exception e){Console.Error.WriteLine(e.Message);return 1;}
 }
}
