// Bound just the spawned cargo tree. Windows job commit limit includes rustc and link.exe.
using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Diagnostics;
using System.Text;
class CompilePair {
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
 struct Startup {public int size; public string reserved,desktop,title;
 public int x,y,w,h,cx,cy,attr,flags; public short show,res;public IntPtr data,input,output,error;}
 struct Handles {public IntPtr process,thread;public int pid,tid;}
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern bool CreateProcess(string app,string command,IntPtr pa,IntPtr ta,bool inherit,uint flags,IntPtr env,string dir,ref Startup si,out Handles pi);
 [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr p,uint ms);
 [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr p,out int code);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
 [DllImport("kernel32.dll")] static extern IntPtr CreateJobObject(IntPtr attr,string name);
 [DllImport("kernel32.dll")] static extern bool SetInformationJobObject(IntPtr h,int c,byte[] data,int size);
 [DllImport("kernel32.dll")] static extern bool QueryInformationJobObject(IntPtr h,int c,[Out]byte[] data,int size,IntPtr len);
 [DllImport("kernel32.dll")] static extern bool AssignProcessToJobObject(IntPtr h,IntPtr p);
 [DllImport("kernel32.dll")] static extern bool TerminateProcess(IntPtr p,uint code);
 [DllImport("kernel32.dll")] static extern uint ResumeThread(IntPtr h);
 public static long[] Stats;public static double Peak;
 public static int Run(string app,string args,string dir){
 return RunTree(app,args,dir,256);
 }
 // Separate build envelope for the actual full project. Synthetic jobs stay at 256.
 public static int Project(string app,string dir,bool one){
 string known=Path.GetFullPath(@"evidence\increment04");
 if(dir!=known || !File.Exists(Path.Combine(dir,"Cargo.lock")))return -9;
 return RunTree(app,"build --offline --locked --jobs "+(one?1:2),dir,512);
 }
 static int RunTree(string app,string args,string dir,long limit){
 var job=CreateJobObject(IntPtr.Zero,null);
 if(job==IntPtr.Zero)return -1;
 try{
 // JOBOBJECT_EXTENDED_LIMIT_INFORMATION on x64
 byte[] buf=new byte[144];Buffer.BlockCopy(BitConverter.GetBytes(0x2200),0,buf,16,4);
 Buffer.BlockCopy(BitConverter.GetBytes(limit*1024*1024),0,buf,120,8);
 if(!SetInformationJobObject(job,9,buf,buf.Length))return -2;
 var si=new Startup{size=Marshal.SizeOf(typeof(Startup))};
 Handles h;
 if(!CreateProcess(app,"\""+app+"\" "+args,IntPtr.Zero,IntPtr.Zero,false,0x08000004,IntPtr.Zero,dir,ref si,out h))return -3;
 try{
 if(!AssignProcessToJobObject(job,h.process)){TerminateProcess(h.process,5);return -4;}
 if(ResumeThread(h.thread)==0xffffffff||WaitForSingleObject(h.process,30000)!=0)return -5;
 if(!QueryInformationJobObject(job,9,buf,buf.Length,IntPtr.Zero))return -6;
 Peak=BitConverter.ToInt64(buf,136)/1048576.0;
 Console.Write("peakMiB={0:F2} ",Peak);
 var metrics=new byte[96];
 if(!QueryInformationJobObject(job,8,metrics,metrics.Length,IntPtr.Zero))return -8;
 Stats=new long[12];Buffer.BlockCopy(metrics,0,Stats,0,96);
 int code;return GetExitCodeProcess(h.process,out code)?code:-7;
 }finally{CloseHandle(h.thread);CloseHandle(h.process);}
 }finally{CloseHandle(job);}
 }
 static void Write(string path,string text){
 using(var sw=new StreamWriter(new FileStream(path,FileMode.CreateNew)))sw.Write(text);
 }
 static int Main(){
 if(IntPtr.Size!=8||Environment.ProcessorCount<8||new DriveInfo("C").AvailableFreeSpace<10737418240L)return 2;
 var cargo=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile),@".cargo\bin\cargo.exe");
 var root=Directory.GetCurrentDirectory();
 if(!root.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||!File.Exists(cargo))return 3;
 var dir=Path.Combine(root,"evidence","rust-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(dir);
 foreach(string name in new[]{"one","two","verify"}){
 string path=Path.Combine(dir,name);Directory.CreateDirectory(path);
 string cfg="[package]\nname=\""+name+"\"\nversion=\"0.1.0\"\nedition=\"2024\"\n";
 if(name=="verify"){
 cfg+="[[bin]]\nname=\"verify\"\npath=\"main.rs\"\n[dependencies]\none={path=\"../one\"}\ntwo={path=\"../two\"}\n";
 Write(Path.Combine(path,"main.rs"),"fn main(){assert_eq!(one::sum()+two::sum(),999000);}");
 }else{
 cfg+="[lib]\npath=\"lib.rs\"\n";
 Write(Path.Combine(path,"lib.rs"),"pub fn sum()->u64{(0..1000).sum()}");
 }
 Write(Path.Combine(path,"Cargo.toml"),cfg);
 }
 Write(Path.Combine(dir,"Cargo.toml"),"[workspace]\nresolver=\"3\"\nmembers=[\"one\",\"two\",\"verify\"]\n[profile.release]\ncodegen-units=1\n");
 Environment.SetEnvironmentVariable("CARGO_TARGET_DIR",null);
 if(Run(cargo,"generate-lockfile --offline",dir)!=0)return 4;
 for(int r=-1;r<5;r++)for(int k=0;k<3;k++){
 int jobs=(r+k)%2==0?2:1;
 string target="trial"+r+"x"+k;
 var watch=Stopwatch.StartNew();
 int status=Run(cargo,"build --offline --locked --release --jobs "+jobs+" --target-dir "+target,dir);
 watch.Stop();
 int check=status==0?Run(Path.Combine(dir,target,@"release\verify.exe"),"",dir):-1;
 Console.WriteLine("round={0} jobs={1} ms={2} build={3} verify={4}",r,jobs,watch.ElapsedMilliseconds,status,check);
 if(status!=0||check!=0)return 5;
 }
 return 0;
 }
}
