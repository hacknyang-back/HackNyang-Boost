// Full incremental host build plus one small indexing queue and an in-process
// local HTML document. Only on Desk's private, non-input desktop.
using System;
using System.IO;
using System.Linq;
using System.Diagnostics;
using System.Threading;
using System.Windows.Forms;
using System.Security.Cryptography;
using System.Globalization;
using System.Collections.Generic;

class Increment {
 static readonly string dir=Path.GetFullPath(@"evidence\increment04");
 static readonly string cargo=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),@".cargo\bin\cargo.exe");
 static readonly string exe=Path.Combine(dir,@"target\debug\HackNyangBoost.exe");
 static readonly ManualResetEvent ready=new ManualResetEvent(false);
 static int ticks;
 static void Browser(){
   var form=new Research(){Width=340,Height=230,ShowInTaskbar=false};
   var browser=new WebBrowser{Left=0,Top=75,Width=300,Height=100,AllowWebBrowserDrop=false,IsWebBrowserContextMenuEnabled=false,WebBrowserShortcutsEnabled=false};
   form.Controls.Add(browser);
   browser.DocumentCompleted+=(s,e)=>{
     var doc=browser.Document;
     if(doc==null||doc.GetElementById("local")==null)return;
     browser.AllowNavigation=false;
     var label=doc.GetElementById("local");
     Research.BrowserTick=()=>{
       label.InnerText="Local page "+(++ticks);
       if(label.OffsetRectangle.Width<1)throw new Exception("layout");
       browser.Update();
     };
     ready.Set();
   };
   form.Shown+=(s,e)=>browser.DocumentText="<html><body><p id='local'>Local test</p></body></html>";
   Application.Run(form);
 }
 static double Ms(long ticks){return ticks*1000.0/Stopwatch.Frequency;}
 static string Times(IEnumerable<double> a){return String.Join(" ",a.Select(x=>x.ToString("F4")));}
 static string expected;
 static void Trial(StreamWriter log,int round,int order,char mode,FileStream f) {
   string revision=Guid.NewGuid().ToString("N");
   Environment.SetEnvironmentVariable("BOOST_REV",revision);
   bool wait=mode=='B'||mode=='E',single=mode=='C'||mode=='E',early=mode=='D'||mode=='E';
   var watch=new Stopwatch();var replies=new List<double>();string result=null;
   var data=new byte[65536];long indexed=0;
   using(var start=new ManualResetEvent(false))
   using(var process=Process.GetCurrentProcess()){
    var index=new Thread(()=>{
     start.WaitOne();
     using(var sha=SHA256.Create()){
      for(int pass=0;pass<12;pass++){
       long at=Stopwatch.GetTimestamp();f.Position=0;
       for(int i=0;i<128;i++){
        if(f.Read(data,0,data.Length)!=data.Length)throw new Exception("short file");
        sha.TransformBlock(data,0,data.Length,data,0);
        if(i==(early?0:127)){
          var saved=f.Position;f.Position=0;
          if(f.ReadByte()!=41)throw new Exception("lookup");
          f.Position=saved;replies.Add(Ms(Stopwatch.GetTimestamp()-at));
        }
       }
      }
      sha.TransformFinalBlock(data,0,0);result=BitConverter.ToString(sha.Hash);
      indexed=watch.ElapsedTicks;
     }
    });
    index.IsBackground=true;index.Start();
    int before=ticks;
    var probe=new Research.Probe();
    var baseCpu=process.TotalProcessorTime;
    watch.Start();start.Set();
    if(wait&&!index.Join(5000))throw new Exception("queue did not drain");
    double delay=watch.Elapsed.TotalMilliseconds;
    int code=CompilePair.Project(cargo,dir,single);
    long done=watch.ElapsedTicks;
    if(!index.Join(5000))throw new Exception("worker timeout");
    var cpu=(process.TotalProcessorTime-baseCpu).TotalMilliseconds;
    probe.Dispose();
    process.Refresh();double memory=process.PeakPagedMemorySize64/1048576.0;
    var a=CompilePair.Stats;var peak=CompilePair.Peak;
    int valid=code==0?CompilePair.Run(exe,"--verify-fixture",dir):-1;
    if(expected==null)expected=result;
    log.WriteLine("{0},{1},{2},{3},{4},{5:F3},{6:F3},{7:F3},{8:F3},{9:F3},{10},{11},{12:F3},{13:F3},{14},{15},{16},{17},{18}",
     round,order,mode,code,valid,delay,Ms(done)-delay,Ms(Math.Max(done,indexed)),a==null?-1:(a[0]+a[1])/10000.0,peak,
     a==null?-1:a[9],a==null?-1:a[10],cpu,memory,ticks-before,Times(probe.arrival),Times(probe.draw),Times(replies),result);
    log.Flush();
    if(code!=0||valid!=37||expected!=result||ticks-before<1||memory>=256)throw new Exception("validation");
   }
 }
 static int Main(string[] args){
  Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
  if(args.Length!=1||!(args[0]=="pilot"||args[0]=="run")||IntPtr.Size!=8||Environment.ProcessorCount<8||
     !dir.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||new DriveInfo("C").AvailableFreeSpace<10737418240L)return 2;
  for(var d=new DirectoryInfo(dir);d!=null;d=d.Parent)if((d.Attributes&FileAttributes.ReparsePoint)!=0)return 3;
  using(var sha=SHA256.Create()){
    if(BitConverter.ToString(sha.ComputeHash(File.ReadAllBytes(Path.Combine(dir,@"src\main.rs")))).Replace("-","")!="E57B38A67C941476AAB40BFFB9C4A56924599489593E70F5846F549FFEB612E6")return 4;
  }
  Environment.SetEnvironmentVariable("CARGO_TARGET_DIR",Path.Combine(dir,"target"));
  Environment.SetEnvironmentVariable("CARGO_PROFILE_DEV_DEBUG","0");
  Environment.SetEnvironmentVariable("CARGO_PROFILE_DEV_CODEGEN_UNITS","1");
  Environment.SetEnvironmentVariable("CARGO_INCREMENTAL","1");
  string root=Path.Combine("evidence","increment-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(root);
  using(var log=new StreamWriter(new FileStream(Path.Combine(root,"values.csv"),FileMode.CreateNew))){
   try{
    var ui=new Thread(Browser){IsBackground=true};ui.SetApartmentState(ApartmentState.STA);ui.Start();
    if(!ready.WaitOne(10000)||!Research.Started().WaitOne(5000))throw new Exception("local HTML");
    using(var f=new FileStream(Path.Combine(root,"index.bin"),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None,65536,FileOptions.DeleteOnClose)){
     byte[] data=Enumerable.Repeat((byte)41,65536).ToArray();
     for(int i=0;i<128;i++)f.Write(data,0,data.Length);f.Flush();
     log.WriteLine("round,order,mode,build,verify,queue,compile,total,cpu,commit,read,write,helperCpu,helperPeak,events,dispatch,layout,lookup,hash");
     for(int i=-1;i<(args[0]=="pilot"?0:5);i++){
      string order=i<0?"A":new[]{"ABCDE","BCDEA","CDEAB","DEABC","EABCD"}[i];
      for(int j=0;j<order.Length;j++){
       if(new DriveInfo("C").AvailableFreeSpace<10737418240L)return 7;
       Trial(log,i,j,order[j],f);Thread.Sleep(350);
      }
     }
    }
    return 0;
   }catch(Exception e){log.WriteLine("ERROR "+e.Message);return 5;}
  }
 }
}