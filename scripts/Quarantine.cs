// Test only. No path arguments. Hold a DELETE-capable handle from validation through mutation.
using System;
using System.IO;
using System.Security.Cryptography;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
using System.Diagnostics;
using System.Reflection;
class Quarantine {
 [StructLayout(LayoutKind.Sequential)]struct Info{
 public uint attr;public longDummy created,access,write;public uint volume,hi,lo,links,idHi,idLo;
 }
 [StructLayout(LayoutKind.Sequential)]struct longDummy{public uint low,high;}
 [DllImport("kernel32.dll",SetLastError=true)]static extern bool GetFileInformationByHandle(SafeFileHandle h,out Info data);
 [DllImport("kernel32.dll",SetLastError=true)]static extern bool SetFileInformationByHandle(SafeFileHandle h,int cls,byte[] data,int size);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]static extern SafeFileHandle CreateFile(string p,uint access,int share,IntPtr sec,int mode,uint flags,IntPtr template);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]static extern bool CreateHardLink(string link,string path,IntPtr reserved);
 static void Check(bool value){if(!value)throw new InvalidOperationException("isolated verification failed "+Marshal.GetLastWin32Error());}
 static string Stamp(SafeFileHandle h){
 Info x;Check(GetFileInformationByHandle(h,out x));
 Check((x.attr&0x441410)==0&&x.links==1&&x.hi==0&&x.lo==8192);
 return String.Join("-",x.volume,x.idHi,x.idLo,x.created.high,x.created.low,x.write.high,x.write.low,x.lo,x.links);
 }
 static string Hash(FileStream f){
 f.Position=0;using(var sha=SHA256.Create())return BitConverter.ToString(sha.ComputeHash(f));
 }
 static bool Move(SafeFileHandle h,string dest){
 var text=Encoding.Unicode.GetBytes(dest);byte[] b=new byte[20+text.Length+8];
 Buffer.BlockCopy(BitConverter.GetBytes(text.Length),0,b,16,4);
 Buffer.BlockCopy(text,0,b,20,text.Length);
 return SetFileInformationByHandle(h,3,b,b.Length);
 }
 static FileStream Open(string path){
 var h=CreateFile(path,0x80010000,0,IntPtr.Zero,3,0x200000,IntPtr.Zero);
 Check(!h.IsInvalid);
 return new FileStream(h,FileAccess.Read);
 }
 static void Seed(string path){
 using(var file=new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None)){
 var data=new byte[8192];new Random(1729).NextBytes(data);file.Write(data,0,data.Length);file.Flush(true);
 }
 }
 static long Free(){return new DriveInfo("C").AvailableFreeSpace;}

 // A child owns a fresh, synthetic object. The test supervisor has the only recovery receipt.
 static int CrashTest(string root){
 if(Environment.GetEnvironmentVariable("BOOST_HOLD_TEST")=="worker"){
 var key=Guid.NewGuid().ToString("N");
 var dir=Path.Combine(root,"interrupted-"+key);
 Check(!Directory.Exists(dir));Directory.CreateDirectory(dir);
 Check((File.GetAttributes(dir)&FileAttributes.ReparsePoint)==0);
 var file=Path.Combine(dir,"generated");Seed(file);
 using(var f=Open(file)){
 var stamp=Stamp(f.SafeFileHandle);var hash=Hash(f);
 Check(Move(f.SafeFileHandle,Path.Combine(dir,"pending")));
 Console.WriteLine(key+" "+stamp+" "+hash);Console.Out.Flush();
 System.Threading.Thread.Sleep(30000);
 }
 return 3;
 }
 var start=new ProcessStartInfo(Assembly.GetExecutingAssembly().Location,"--crash-test"){
 UseShellExecute=false,CreateNoWindow=true,RedirectStandardOutput=true};
 start.EnvironmentVariables["BOOST_HOLD_TEST"]="worker";
 string[] row;
 using(var child=Process.Start(start)){
 try{
 var signal=child.StandardOutput.ReadLineAsync();
 Check(signal.Wait(15000)&&signal.Result!=null&&!child.HasExited);
 row=signal.Result.Split(' ');
 }finally{if(!child.HasExited)child.Kill();Check(child.WaitForExit(5000));}
 }
 Guid id;Check(row.Length==3);
 Check(Guid.TryParseExact(row[0],"N",out id));
 var own=Path.Combine(root,"interrupted-"+id.ToString("N"));
 Check((File.GetAttributes(own)&FileAttributes.ReparsePoint)==0);
 var held=Path.Combine(own,"pending");var original=Path.Combine(own,"generated");
 Check(!File.Exists(original)&&File.Exists(held));
 using(var f=Open(held)){
 Check(Stamp(f.SafeFileHandle)==row[1]&&Hash(f)==row[2]);
 Check(Move(f.SafeFileHandle,original));
 }
 using(var f=Open(original))Check(Stamp(f.SafeFileHandle)==row[1]&&Hash(f)==row[2]);
 Check(!File.Exists(held));Console.WriteLine("보류 직후 시험 자식 강제 종료 · 객체 확인 · 원위치 복원 · SHA-256 일치");
 return 0;
 }
 // Consume approval even on a failed check. A retry needs a new preview.
 static bool Claim(ref int ticket,int generation,long remaining){
 int issued=ticket;ticket=-1;
 return generation>=0 && issued==generation && remaining>=10737418240L;
 }
 static void FailedPlan(string root){
 var dir=Path.Combine(root,"refused-"+Guid.NewGuid().ToString("N"));
 Directory.CreateDirectory(dir);
 var source=Path.Combine(dir,"generated");var target=Path.Combine(dir,"hold");
 Seed(source);
 using(var f=Open(source)){
 var old=Stamp(f.SafeFileHandle);var expected=Hash(f);int ticket=1;
 Check(!Claim(ref ticket,1,0));
 Check(!Claim(ref ticket,1,Free()));
 ticket=2;Check(!Claim(ref ticket,3,Free()));
 Check(old==Stamp(f.SafeFileHandle)&&Hash(f)==expected&&!File.Exists(target));
 }
 Console.WriteLine("합성 1건 8192 B · 여유 0 주입, 승인 재사용, 세대 변경 거부 · 원본 보존");
 }
 static int Main(string[] args){try{return Run(args);}catch(Exception e){Console.WriteLine(e);return 1;}}
 static int Run(string[] args){
 if(IntPtr.Size!=8)return 2;
 var root=Path.GetDirectoryName(Assembly.GetExecutingAssembly().Location);
 Check(root.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)&&Free()>10737418240L);
 for(var d=new DirectoryInfo(root);d!=null;d=d.Parent)Check((d.Attributes&FileAttributes.ReparsePoint)==0);
 if(args.Length==1&&args[0]=="--crash-test")return CrashTest(root);
 if(args.Length==1&&args[0]=="--refusal-test"){FailedPlan(root);return 0;}
 if(args.Length!=0)return 2;
 var own=Path.Combine(root,"isolation-"+Guid.NewGuid().ToString("N"));Directory.CreateDirectory(own);
 var before=Free();
 for(int round=0;round<5;round++){
 var original=Path.Combine(own,"own"+round);
 var held=Path.Combine(own,"hold"+round);
 Seed(original);string stamp,hash;
 using(var f=Open(original)){stamp=Stamp(f.SafeFileHandle);hash=Hash(f);}
 Console.WriteLine("세대 {0} · 합성 1건 8192 B · 예상 확보 미확인 · 이동 직전 취소 가능 · 다중 링크/변경 제외",round);
 if(round==2){Check(CreateHardLink(held,original,IntPtr.Zero));bool refused=false;using(var f=Open(original)){try{Stamp(f.SafeFileHandle);}catch(InvalidOperationException){refused=true;}}Check(refused);continue;}
 if(round==3){File.Move(original,held);Seed(original);using(var f=Open(original))Check(stamp!=Stamp(f.SafeFileHandle));continue;}
 var approval=round;
 using(var f=Open(original)){
 var h=f.SafeFileHandle;
 Check(stamp==Stamp(h)&&hash==Hash(f)&&Claim(ref approval,round,Free()));
 Check(!Claim(ref approval,round,Free()));
 if(round==4){Seed(held);Check(!Move(h,held));Check(Hash(f)==hash);continue;}
 Check(Move(h,held));
 }
 Check(!File.Exists(original)&&File.Exists(held)&&approval!=round);
 using(var f=Open(held)){
 Check(Stamp(f.SafeFileHandle)==stamp&&Hash(f)==hash);
 if(round==0){Check(Move(f.SafeFileHandle,original));}
 if(round==1){
 long a=Free();Check(SetFileInformationByHandle(f.SafeFileHandle,4,new byte[]{1,0,0,0},4));
 f.Dispose();Check(!File.Exists(held));Console.WriteLine("별도 합성 제거 1건 · 관측 여유 차이 {0}",Free()-a);
 }
 }
 if(round==0)using(var f=Open(original))Check(Hash(f)==hash&&Stamp(f.SafeFileHandle)==stamp);
 }
 Console.WriteLine("해시·복원·별도 제거·하드 링크 거부·교체 거부·선점 보존 통과 · 전체 여유 차이 {0}",Free()-before);
 return 0;
 }
}
