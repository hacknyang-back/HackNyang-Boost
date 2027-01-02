// .NET Framework 4.x 시험 도구. 자신이 실행한 한 창만 조작하고 캡처한다.
using System;
using System.IO;
using System.Drawing;
using System.Diagnostics;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;
using System.Linq;
using System.Collections.Generic;
using System.Globalization;
using Microsoft.Win32.SafeHandles;

partial class CheckWindow {
 [StructLayout(LayoutKind.Sequential)] struct FocusInfo {public int size,flags; public IntPtr active,focus,capture,menu,move,caret; public Rectangle area;}
 [DllImport("user32.dll")] static extern bool GetGUIThreadInfo(uint tid,ref FocusInfo info);
 [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window,out uint pid);
 static void PostEnter(int id){
 var info=new FocusInfo{size=Marshal.SizeOf(typeof(FocusInfo))};
 uint pid;
 var tid=GetWindowThreadProcessId(w,out pid);
 var target=GetDlgItem(w,id);
 if(GetGUIThreadInfo(tid,ref info)&&info.focus==target)Note("실제 초점 확인 "+id);
 else Note("비활성 또는 초점 없음 · 시험 창 자식 컨트롤 지정 "+id);
 if(!IsWindowVisible(target)||!IsWindowEnabled(target))throw new Exception("버튼 사용 불가");
 if(pid!=p.Id||target==IntPtr.Zero||!PostMessage(target,256,(IntPtr)13,IntPtr.Zero))throw new Exception("시험 키 전송 실패");
 }
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern bool PostMessage(IntPtr w,uint msg,IntPtr wp,IntPtr lp);
 [DllImport("user32.dll")] static extern IntPtr GetDlgItem(IntPtr w,int id);
 [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr w,int mode);
 [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
 [DllImport("user32.dll")] static extern bool IsWindowEnabled(IntPtr w);
 [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr w,out Rectangle rect);
 [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr w,IntPtr dc,uint flags);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr w,int msg,IntPtr wp,IntPtr lp);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int SendMessage(IntPtr w,int msg,int wp,StringBuilder sb);
 [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr c);
 [DllImport("user32.dll")] static extern int GetDpiForWindow(IntPtr w);
 [DllImport("kernel32.dll")] static extern bool GetProcessIoCounters(IntPtr p,out Io data);
 [StructLayout(LayoutKind.Sequential)] struct Io {public ulong reads,writes,other,readBytes,writeBytes,otherBytes;}
 [DllImport("iphlpapi.dll")] static extern uint GetExtendedTcpTable(IntPtr buf,ref int len,bool sort,int family,int type,int reserved);
 [DllImport("iphlpapi.dll")] static extern uint GetExtendedUdpTable(IntPtr buf,ref int len,bool sort,int family,int type,int reserved);
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
 struct Proc {public uint size,usage,id; public IntPtr heap; public uint module,threads,parent; public int priority; public uint flags; [MarshalAs(UnmanagedType.ByValTStr,SizeConst=260)]public string name;}
 [DllImport("kernel32.dll")] static extern IntPtr CreateToolhelp32Snapshot(uint flags,uint pid);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr handle);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32FirstW(IntPtr snap, ref Proc row);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool Process32NextW(IntPtr snap, ref Proc row);
 static Dictionary<string,long> peaks = new Dictionary<string,long>();
 static long TreeMemory(){
 var h=CreateToolhelp32Snapshot(2,0);
 var d=new Dictionary<int,int>();
 long bytes=0;
 try{
 var r=new Proc();r.size=(uint)Marshal.SizeOf(typeof(Proc));
 if(!Process32FirstW(h,ref r))throw new Exception("목록 조회 실패");
 do{d[(int)r.id]=(int)r.parent;}while(Process32NextW(h,ref r));
 }finally{CloseHandle(h);}
 foreach(int id in d.Keys){
 int current=id;
 for(int step=0;step<5;step++){
 if(current==p.Id){
 try{using(var x=Process.GetProcessById(id)){long size=x.WorkingSet64;bytes+=size;
 string name=x.ProcessName;
 if(!peaks.ContainsKey(name)||peaks[name]<size)peaks[name]=size;}}catch(ArgumentException){}catch(InvalidOperationException){}
 break;
 }
 if(!d.TryGetValue(current,out current))break;
 }
 }
 return bytes;
 }
 static Process p;
 static IntPtr w;
 static string output;
 static StreamWriter log;
 static void Note(string s){Console.WriteLine(s);log.WriteLine(s);log.Flush();}
 static int Endpoints(){
 int count=0;
 foreach(int family in new[]{2,23})foreach(bool tcp in new[]{true,false}){
 int n=0;
 if(tcp)GetExtendedTcpTable(IntPtr.Zero,ref n,false,family,5,0);
 else GetExtendedUdpTable(IntPtr.Zero,ref n,false,family,1,0);
 if(n<4)return -1;
 IntPtr buf=Marshal.AllocHGlobal(n);
 try{
 uint status=tcp?GetExtendedTcpTable(buf,ref n,false,family,5,0):GetExtendedUdpTable(buf,ref n,false,family,1,0);
 if(status!=0)return -1;
 int size=tcp?(family==2?24:56):(family==2?12:28);
 int rows=Marshal.ReadInt32(buf);
 if(rows<0 || rows>(n-4)/size)return -1;
 for(int j=0;j<rows;j++) if(Marshal.ReadInt32(buf,4+(j+1)*size-4)==p.Id)count++;
 }finally{Marshal.FreeHGlobal(buf);}
 }
 return count;
 }
 static bool design,argsCycles;
 static void Board(string page,int[] ids){
 p.Refresh();Note(page+" 상주 MiB "+(p.WorkingSet64/1048576.0).ToString("F2")+" 전용 "+(privateWs.NextValue()/1048576.0).ToString("F2"));
 foreach(int t in new[]{1,2,3,11,12,13}){
 foreach(int dpi in new[]{96,120,144,168,192,240}){
 if(SendMessage(w,0x8051,(IntPtr)t,(IntPtr)dpi)!= (IntPtr)1)throw new Exception("모의 조건 처리 실패");
 Rectangle rect;GetClientRect(w,out rect);
 if(t>10&&(rect.Height>728||rect.Width>1366))throw new Exception("작업 영역 초과");
 foreach(var id in ids){
 var h=GetDlgItem(w,id);Rectangle bounds;
 if(!IsWindowVisible(h)||!GetWindowRect(h,out bounds))throw new Exception("컨트롤 누락 "+id);
 var pt=new Point(bounds.X,bounds.Y);
 ScreenToClient(w,ref pt);
 if(pt.X<0||pt.Y<0||pt.X+bounds.Width-bounds.X>rect.Width||pt.Y+bounds.Height-bounds.Y>rect.Height)throw new Exception("컨트롤 잘림 "+id);
 }
 var file=page+"-"+t+"-"+dpi;
 if(t==1&&dpi==96)file=page;
 if(t==1&&dpi==96 || t==13&&dpi==240)Snap(file);else Thread.Sleep(25);
 int clipped=SendMessage(w,0x8052,IntPtr.Zero,IntPtr.Zero).ToInt32();
 if(clipped!=0)throw new Exception("글자 확인 "+file+" 누적 "+clipped);
 }
 }
 SendMessage(w,0x8051,(IntPtr)1,(IntPtr)96);
 Note(page+" 36조건 확인");
 }
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
 [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h,ref Point pt);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr SendMessage(IntPtr h,int m,IntPtr wp,string value);
 [DllImport("user32.dll")] static extern IntPtr GetLastActivePopup(IntPtr owner);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h,StringBuilder buf,int size);
 static void ApproveBuild(bool yes,bool settle=true){
   WaitFor(123,3000);
   uint pid;
   if(GetWindowThreadProcessId(w,out pid)==0||pid!=p.Id||!PostMessage(w,0x111,(IntPtr)123,GetDlgItem(w,123)))throw new Exception("trial");
   var sw=Stopwatch.StartNew();
   while(sw.ElapsedMilliseconds<5000){
    var dialog=GetLastActivePopup(w);
    var label=new StringBuilder(128);
    if(dialog!=w&&dialog!=IntPtr.Zero&&GetWindowThreadProcessId(dialog,out pid)!=0&&pid==p.Id&&
       GetWindowText(dialog,label,128)>0&&label.ToString()=="신뢰한 프로젝트 한 건"){
      var button=GetDlgItem(dialog,yes?6:7);
      if(button!=IntPtr.Zero&&IsWindowVisible(button)&&PostMessage(button,245,IntPtr.Zero,IntPtr.Zero)){
        if(settle)Thread.Sleep(250);return;
      }
    }
    Thread.Sleep(30);
   }
   throw new Exception("no own confirmation");
 }
 static void Exercise(bool admission){
   Click(118);WaitFor(127,3000);Click(127);
   if(!Text().Contains("시작 프로그램"))throw new Exception("startup");
   Note(Text().Split('\n')[1]);Click(122);Click(123);
   if(!Text().Contains("덮어쓰지"))throw new Exception("manual conflict");
   Click(124);Click(123);
   if(!Text().Contains("처음 켬 / 최근 끔"))throw new Exception("manual difference");
   Click(124);Click(122);
   if(!Text().Contains("원래 값과 같아요"))throw new Exception("manual revert");
   Click(124);Click(124);
   for(int i=1;i<=9;i++){
     Click(120);Note(Text().Split('\n')[0]);
     if(i==6)Note(Text().Split('\n')[2]);
     if(i==8||i==9){
       Click(121);
       if(!Ready(123)){if(i==9)throw new Exception("topmost unsupported");Note("capture unavailable");continue;}
       Click(123);Note(Text().Split('\n').First(x=>x.Contains("확인")||x.Contains("실패")));
       if(!Text().Contains("적용 후 값 확인"))throw new Exception("window apply");
       Click(122);Click(123);
       if(!Text().Contains("원복 후 이전 값 확인"))throw new Exception("window restore");
       Note("window restored "+i);
     }
   }
   Click(106);Click(128);Click(119);Click(120);
   if(!Text().Contains("8 GiB · 4 vCPU"))throw new Exception("capacity");
   Click(106);Click(121);WaitFor(124,3000);Thread.Sleep(13000);Click(128);
   if(!Text().Contains("호스트 프로세스"))throw new Exception("observation");
   Note(Text());Click(106);Click(129);WaitFor(130,3000);
   Click(119);SendMessage(GetDlgItem(w,130),12,IntPtr.Zero,"C:\\..\\test");Click(120);
   if(Ready(123))throw new Exception("invalid path");
   string dir=Path.Combine(output,"cargo-case");
   if(!CreateDirectory(dir,IntPtr.Zero))throw new Exception("fresh");
   File.WriteAllText(Path.Combine(dir,"Cargo.toml"),"[workspace]\n[package]\nname=\"trial\"\nversion=\"0.1.0\"\nedition=\"2024\"\n[[bin]]\nname=\"trial\"\npath=\"main.rs\"\n");
   File.WriteAllText(Path.Combine(dir,"Cargo.lock"),"version = 4\n\n[[package]]\nname = \"trial\"\nversion = \"0.1.0\"\n");
   File.WriteAllText(Path.Combine(dir,"main.rs"),"fn main(){ std::process::exit(43); }");
   var path=Path.Combine(dir,@"target\boost-build\debug\trial.exe");
   SendMessage(GetDlgItem(w,130),12,IntPtr.Zero,dir);Click(120);ApproveBuild(false);
   if(File.Exists(path)||!Ready(123))throw new Exception("refusal");
   File.AppendAllText(Path.Combine(dir,"Cargo.toml"),"\n# change\n");
   ApproveBuild(true);WaitFor(130,3000);
   if(File.Exists(path)||!Text().Contains("실행하지"))throw new Exception("changed");
   Click(121);Click(120);ApproveBuild(true);WaitFor(122,3000);Click(122);
   if(File.Exists(path)||!Text().Contains("실행하지 않았습니다")||!Text().Contains("조건부 대기 1건 · 작업자 전달 0건 · 만료 0건(0.0%) · 취소 1건 · 차단 0건"))throw new Exception("cancel");
   Click(121);Click(120);ApproveBuild(true);WaitFor(130,45000);
   if(!Text().Contains("성공")||!File.Exists(path))throw new Exception("build "+Text().Split('\n')[1]);
   using(var child=Process.Start(new ProcessStartInfo(path){CreateNoWindow=true,UseShellExecute=false})){
      if(!child.WaitForExit(8000)||child.ExitCode!=43)throw new Exception("verification");
   }
   Note(Text().Split('\n').First(x=>x.Contains("성공")));
   if(!admission){
     File.WriteAllText(Path.Combine(dir,"main.rs"),"compile_error!(\"controlled failure\");");
     Click(120);ApproveBuild(true);WaitFor(130,45000);
     if(!Text().Contains("즉시 · 1개 · 실패")||!Text().Contains("조건부 대기 1건"))throw new Exception("mixed failure");
     Note("intentional build failure tracked separately");
   }
   if(admission){
     File.WriteAllText(Path.Combine(dir,"main.rs"),"fn main(){ std::process::exit(44); }");
     Click(119);Click(121);Click(120);ApproveBuild(true);WaitFor(130,155000);
     var line=Text().Split('\n').FirstOrDefault(x=>x.Contains("조건부 · 2개 · 성공"));
     var summary=Text().Split('\n').First(x=>x.StartsWith("조건부 대기 2건"));
     if(line==null && !(summary.Contains("만료 1건(50.0%)")||summary.Contains("취소 2건")))throw new Exception("admission "+Text().Split('\n')[1]);
     if(line!=null&&!summary.Contains("작업자 전달 1건"))throw new Exception("handoff");
     Note(summary);Note(line??Text().Split('\n')[1]);
     using(var child=Process.Start(new ProcessStartInfo(path){CreateNoWindow=true,UseShellExecute=false})){
       if(!child.WaitForExit(8000)||child.ExitCode!=(line==null?43:44))throw new Exception("result");
     }
   }
   Click(106);Click(121);Note("workflow ok");
 }
 static void NewPages(){
 Click(118);WaitFor(119,2000);
 if(design){Board("10-work",new[]{106,119,120,121,122,123,127,128,129});
 Click(127);Board("17-windows",new[]{106,119,120,121,122,123,124});Click(106);
 Click(128);Board("18-vm",new[]{106,119,120,121});Click(106);
 Click(129);Board("19-build",new[]{106,119,120,121,130});Click(106);
 }
 Click(120);Click(120);
 if(!Text().Contains("★ 지금 필요"))throw new Exception("그룹 선택");
 SendMessage(GetDlgItem(w,126),12,IntPtr.Zero,"TEST-별칭");Click(124);
 if(!Text().Contains("TEST-별칭"))throw new Exception("별칭 저장");
 if(design)Board("11-groups",new[]{106,119,120,121,122,123,124,126});
 Click(106);Click(119);WaitFor(125,2000);
 if(design)Board("12-storage",new[]{106,119,120,125});
 var dir=Path.Combine(output,"scope");
 Directory.CreateDirectory(dir);
 using(var f=new FileStream(Path.Combine(dir,"한글.bin"),FileMode.CreateNew,FileAccess.Write)){f.Write(new byte[8192],0,8192);}
 if(SendMessage(GetDlgItem(w,125),12,IntPtr.Zero,dir)==IntPtr.Zero)throw new Exception("경로 입력 실패");Thread.Sleep(400);Click(120);Thread.Sleep(450);Click(120);
 Thread.Sleep(700);WaitFor(125,5000);if(!Text().Contains("1개 파일")||!Text().Contains("삭제 0건"))throw new Exception("정리 계획 "+Text().Replace(dir,"(시험 폴더)"));
 Click(106);Thread.Sleep(400);Click(121);WaitFor(124,3000);
 if(design){Board("14-watch",new[]{106,119,120,121,122,123,124});Click(122);Board("15-study",new[]{106,119,120,121,126,124});Click(106);}
 Click(124);
 if(design)Board("13-next",new[]{106,119,120,121,122});
 Thread.Sleep(500);Click(122);Thread.Sleep(450);Click(123);Click(121);Thread.Sleep(450);Click(124);
 if(!Text().Contains("끊김 1회"))throw new Exception("완료 표시");
 Click(106);var sample=Stopwatch.StartNew();
 while(!Text().Contains("접근 거부 ")){if(sample.ElapsedMilliseconds>15000)throw new Exception("관찰 표본 "+Text().Split('\n')[0]);Thread.Sleep(250);}
 Note("관찰 표본 대기 ms "+sample.ElapsedMilliseconds);
 Click(121);WaitFor(122,3000);Click(106);
 Note("작업 그룹·저장소·관찰·완료 표시 확인");
 }
 // Fixed, zero-length synthetic files in a fresh sibling of this test executable only.
 [StructLayout(LayoutKind.Sequential)] struct FileStamp {
 public uint attr,createdLo,createdHi,accessLo,accessHi,writeLo,writeHi,volume,sizeHi,sizeLo,links,idHi,idLo;
 public bool Matches(FileStamp s){
 return attr==s.attr && createdLo==s.createdLo && createdHi==s.createdHi &&
 writeLo==s.writeLo && writeHi==s.writeHi && volume==s.volume && idHi==s.idHi && idLo==s.idLo &&
 sizeLo==0 && sizeHi==0 && s.sizeLo==0 && s.sizeHi==0 && s.links==1 && links==1 && (attr&0x441410)==0;
 }
 }
 [DllImport("kernel32.dll",SetLastError=true,CharSet=CharSet.Unicode)]static extern SafeFileHandle CreateFile(string path,uint rights,int share,IntPtr sa,int disposition,int flags,IntPtr template);
 [DllImport("kernel32.dll",SetLastError=true,CharSet=CharSet.Unicode)]static extern bool CreateDirectory(string path,IntPtr sa);
 [DllImport("kernel32.dll")]static extern bool GetFileInformationByHandle(SafeFileHandle h,out FileStamp info);
 [DllImport("kernel32.dll")]static extern bool SetFileInformationByHandle(SafeFileHandle h,int cls,byte[] info,int size);
 static void ScaleTest(int count){
 string root=Path.GetDirectoryName(typeof(CheckWindow).Assembly.Location);
 if(!root.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||!Path.GetFileName(root).Equals("evidence",StringComparison.OrdinalIgnoreCase))throw new Exception("scope");
 for(var d=new DirectoryInfo(root);d!=null;d=d.Parent)if((d.Attributes&FileAttributes.ReparsePoint)!=0)throw new Exception("boundary");
 var drive=new DriveInfo("C");
 var before=drive.AvailableFreeSpace;
 if(before<10737418240L||drive.DriveFormat!="NTFS")throw new Exception("volume");
 string dir=Path.Combine(root,"empty-"+Guid.NewGuid().ToString("N"));
 if(!CreateDirectory(dir,IntPtr.Zero))throw new Exception("new directory");
 using(var lockDir=CreateFile(dir,0x80,3,IntPtr.Zero,3,0x02200000,IntPtr.Zero))
 using(var meter=Process.GetCurrentProcess()){
 FileStamp parent;
 if(lockDir.IsInvalid||!GetFileInformationByHandle(lockDir,out parent)||(parent.attr&0x441410)!=16)throw new Exception("directory identity");
 var owned=new FileStamp[count];
 int made=0;var clock=Stopwatch.StartNew();
 Note("합성 빈 파일 "+count+"개 · 본문 0 B · 메타데이터 예산 1 GiB · 파일 ID, 크기, 링크, 시각 변경 시 제거 제외");
 try{
 for(int i=0;i<count;i++){
 if(i%256==0){
 meter.Refresh();p.Refresh();
 if(meter.PrivateMemorySize64+p.PrivateMemorySize64>220L*1048576||drive.AvailableFreeSpace<10737418240L||before-drive.AvailableFreeSpace>1073741824L||clock.Elapsed.TotalMinutes>10)throw new Exception("budget");
 Thread.Sleep(25);
 }
 using(var f=CreateFile(Path.Combine(dir,"e"+i),0x40000080,0,IntPtr.Zero,1,0x00200000,IntPtr.Zero)){
 if(f.IsInvalid||!GetFileInformationByHandle(f,out owned[i])||owned[i].volume!=parent.volume||!owned[i].Matches(owned[i]))throw new Exception("creation");
 made++;
 }
 }
 Note("생성 ms "+clock.ElapsedMilliseconds+" 여유 변화 B "+(drive.AvailableFreeSpace-before));
 Click(118);Click(119);WaitFor(125,5000);
 SendMessage(GetDlgItem(w,125),12,IntPtr.Zero,dir);
 Click(120);Thread.Sleep(450);Click(120);WaitFor(121,5000);
 clock.Restart();double peak=0;int polls=0;
 while(!Ready(125)){
 peak=Math.Max(peak,privateWs.NextValue()/1048576.0);
 if(clock.Elapsed.TotalMinutes>10||peak>64||drive.AvailableFreeSpace<10737418240L){
 Click(122);WaitFor(125,5000);throw new Exception("scan budget");
 }
 if(++polls%200==0)Note("진행 ms "+clock.ElapsedMilliseconds+" 전용 상주 최대 MiB "+peak);
 Thread.Sleep(100);
 }
 Note("검사 ms "+clock.ElapsedMilliseconds+" 전용 상주 최대 MiB "+peak+" 확인 "+polls+"회");
 if(!Text().Contains("선택 범위 완료 · "+count+"개 파일 · 제외·누락 0개"))throw new Exception("scan coverage");
 }finally{
 int removed=0;
 for(int i=0;i<made;i++){
 if(i%256==0)Thread.Sleep(25);
 using(var file=CreateFile(Path.Combine(dir,"e"+i),0x10080,0,IntPtr.Zero,3,0x00200000,IntPtr.Zero)){
 FileStamp current;
 if(!file.IsInvalid&&GetFileInformationByHandle(file,out current)&&owned[i].Matches(current)&&SetFileInformationByHandle(file,4,new byte[]{1,0,0,0},4))removed++;
 }
 }
 Note("자체 합성 생성 "+made+" 제거 승인 "+removed+" 여유 변화 B "+(drive.AvailableFreeSpace-before));
 if(removed!=made||Directory.EnumerateFileSystemEntries(dir).Any())throw new Exception("preserved on verification failure");
 }
 }
 }

 [DllImport("kernel32.dll",SetLastError=true)]
 static extern bool DeviceIoControl(SafeFileHandle h,uint code,ref ushort format,uint length,IntPtr data,uint capacity,out uint returned,IntPtr overlapped);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern uint GetCompressedFileSize(string file,out uint high);
 static void StorageEdge(){
 var drive=new DriveInfo("C");
 if(drive.DriveFormat!="NTFS"||drive.AvailableFreeSpace<10737418240L)throw new Exception("Requires NTFS and space");
 string dir=Path.Combine(output,"ntfs");
 if(!CreateDirectory(dir,IntPtr.Zero))throw new Exception("test directory");
 var compressed=Path.Combine(dir,"own.bin");
 using(var stream=new FileStream(compressed,FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None)){
 byte[] block=Enumerable.Repeat((byte)42,65536).ToArray();
 for(int i=0;i<16;i++)stream.Write(block,0,block.Length);
 stream.Flush(true);
 ushort format=1;uint returned;
 // FSCTL_SET_COMPRESSION, on this newly created file only.
 if(!DeviceIoControl(stream.SafeFileHandle,0x9c040,ref format,2,IntPtr.Zero,0,out returned,IntPtr.Zero))throw new System.ComponentModel.Win32Exception();
 stream.Flush(true);
 }
 uint high;uint size=GetCompressedFileSize(compressed,out high);
 Note("NTFS compressed bytes "+size);
 if(size>=1048576||high!=0)throw new Exception("compressed fixture size");
 if((File.GetAttributes(compressed)&FileAttributes.Compressed)==0)throw new Exception("compression missing");
 Click(118);Click(119);WaitFor(125,3000);
 SendMessage(GetDlgItem(w,125),12,IntPtr.Zero,dir);
 Click(120);Thread.Sleep(450);Click(120);WaitFor(125,5000);
 string line=Text().Split('\n').First(x=>x.Contains("고유 할당"));
 Note(line);
 if(!Text().Contains("선택 범위 완료 · 1개 파일")||!line.Contains("논리 1.00 MiB")||!line.Contains("고유 할당 "+(size/1048576.0).ToString("F2")+" MiB"))throw new Exception("compressed length");
 var owned=new List<FileStream>();
 try{
 for(int i=0;i<3500;i++)owned.Add(new FileStream(Path.Combine(dir,"f"+i),FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite|FileShare.Delete,4096,FileOptions.DeleteOnClose));
 Click(120);Thread.Sleep(450);Click(120);WaitFor(121,3000);
 var timer=Stopwatch.StartNew();
 while(!System.Text.RegularExpressions.Regex.IsMatch(Text(),@"[1-9]\d*개 확인")){
 if(Ready(125)||timer.ElapsedMilliseconds>4000)throw new Exception("no intermediate sample");Thread.Sleep(25);
 }
 Click(121);Thread.Sleep(400);
 if(!Text().Contains("직접 일시정지"))throw new Exception("pause");
 owned.Add(new FileStream(Path.Combine(dir,"late"),FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite|FileShare.Delete,4096,FileOptions.DeleteOnClose));
 Click(121);WaitFor(125,30000);
 Note(Text().Split('\n').First(x=>x.Contains("개 파일")));
 if(!Text().Contains("일부 집계")||!Text().Contains("비교하지 않습니다"))throw new Exception("changed scope accepted");
 }finally{foreach(var f in owned)f.Dispose();}
 }
 static void ScanTest(bool probe,int count){
 if(new DriveInfo("C").AvailableFreeSpace<10737418240L)throw new Exception("test space");
 var dir=Path.Combine(output,"scope");
 Directory.CreateDirectory(dir);
 var files=new List<FileStream>();
 try{
 for(int i=0;i<count;i++){
 files.Add(new FileStream(Path.Combine(dir,"f"+i+".bin"),FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite|FileShare.Delete,4096,FileOptions.DeleteOnClose));
 }
 Click(118);Click(119);WaitFor(125,3000);
 SendMessage(GetDlgItem(w,125),12,IntPtr.Zero,dir);
 Click(120);Thread.Sleep(400);Click(120);WaitFor(121,2000);
 Click(121);Thread.Sleep(420);
 if(!Text().Contains("일시정지"))throw new Exception("pause");
 Click(121);
 double peak=0;var watch=Stopwatch.StartNew();
 while(!Ready(125)){
 peak=Math.Max(peak,privateWs.NextValue()/1048576.0);
 if(watch.ElapsedMilliseconds>60000)throw new Exception("scan timeout");
 Thread.Sleep(50);
 }
 Note("검사 최대 전용 상주 MiB "+peak+" 소요 ms "+watch.ElapsedMilliseconds);
 Note(Text().Split('\n').First(x=>x.Contains("개 파일")));
 if(!Text().Contains("· "+count+"개 파일 · 제외·누락 0개"))throw new Exception("coverage");
 if(count>1000)return;
 Thread.Sleep(410);Click(120);Thread.Sleep(400);Click(120);WaitFor(122,1000);
 var sw=Stopwatch.StartNew();Click(122);
 if(!Text().Contains("취소"))throw new Exception("cancel");
 var ui=sw.Elapsed.TotalMilliseconds;WaitFor(125,2000);
 if(!Text().Contains("취소 요청으로 분석을 중단")||!Text().Contains("일부 집계"))throw new Exception("lost cancel result");
 Note("취소 요청 ms "+ui+" 작업자 결과 수신 ms "+sw.Elapsed.TotalMilliseconds);
 if(ui>250)throw new Exception("slow");
 Thread.Sleep(410);Click(120);Thread.Sleep(400);Click(120);Click(106);Click(106);
 Click(101);WaitFor(108,5000);Thread.Sleep(1500);
 if(probe)Workload("M3");
 Click(102);WaitFor(101,5000);
 Click(118);Click(119);WaitFor(125,15000);
 if(!Text().Contains("· 1000개 파일 · 제외·누락 0개"))throw new Exception("resume");
 Note("측정 중단 후 검사 완료");
 }finally{foreach(var f in files)f.Dispose();}
 }

 static void PairScan(string exe,string mode){
 bool old=mode=="scan-pair";
 var baseExe=mode=="eco"?exe:Path.GetFullPath(mode=="wake"?@"target\dev4a\HackNyangBoost.exe":old?@"target\dev2\HackNyangBoost.exe":@"target\dev3\HackNyangBoost.exe");
 if(mode!="eco"){
 using(var hash=System.Security.Cryptography.SHA256.Create())
 using(var file=File.OpenRead(baseExe))
 if(BitConverter.ToString(hash.ComputeHash(file)).Replace("-","")!=(mode=="wake"?"185CB0060CD9BA88561FF79D3E4897910B2F3B6B3089372BD90B60EA195DECAA":old?"26D6C7BBCCE3125CD688AB3BC046462A3351B7153B70A74B9944821C031F453A":"9CAD207D1CDCDB658AC31CC5762961065D52B8E9CD9B1F51C7C415434B2C7CEB"))throw new Exception("baseline checksum");
 }
 if(new DriveInfo("C").AvailableFreeSpace<10737418240L)throw new Exception("budget");
 var dir=Path.Combine(output,"scope");if(!CreateDirectory(dir,IntPtr.Zero))throw new Exception("new directory");
 var files=new List<FileStream>();string reference=null;
 try{
 for(int i=0;i<4096;i++){
  var name=Path.Combine(dir,"z"+i);
  // Close payload writers before enumeration. NTFS directory entries can
  // still report an old length while a writer is open.
  if(i%64==0){
   using(var f=new FileStream(name,FileMode.CreateNew,FileAccess.Write,FileShare.None))f.Write(new byte[8192],0,8192);
  }else files.Add(new FileStream(name,FileMode.CreateNew,FileAccess.Write,FileShare.ReadWrite|FileShare.Delete,4096,FileOptions.DeleteOnClose));
 }
 using(var logData=new StreamWriter(new FileStream(Path.Combine(output,"scan.csv"),FileMode.CreateNew))){
 logData.WriteLine("round,order,condition,ms,cpu_ms,private_ws,read,write,events");
 for(int r=-1;r<5;r++)for(int k=0;k<3;k++){
  bool test=(r+k)%2!=0;
  Start(test?exe:baseExe);
  Click(118);Click(119);WaitFor(125,3000);
  SendMessage(GetDlgItem(w,125),12,IntPtr.Zero,dir);
  if(test&&mode=="eco")Click(121);
  Click(120);Thread.Sleep(450);
  Io first,last;var events=new List<double>();double peak=0;long nextMemory=0;
  if(!GetProcessIoCounters(p.Handle,out first))throw new Exception("io before");
  p.Refresh();var cpu=p.TotalProcessorTime;var timer=Stopwatch.StartNew();
  Click(120);
  while(!Ready(125)){
    IntPtr reply;long stamp=Stopwatch.GetTimestamp();
    if(SendMessageTimeout(w,14,IntPtr.Zero,IntPtr.Zero,2,1000,out reply)==IntPtr.Zero||reply==IntPtr.Zero)throw new Exception("own probe");
    events.Add((Stopwatch.GetTimestamp()-stamp)*1000.0/Stopwatch.Frequency);
    if(timer.ElapsedMilliseconds>=nextMemory){
      peak=Math.Max(peak,privateWs.NextValue()/1048576.0);
      nextMemory=timer.ElapsedMilliseconds+100;
    }
    if(timer.ElapsedMilliseconds>45000||peak>64)throw new Exception("scan limit");
    Thread.Sleep(10);
  }
  timer.Stop();p.Refresh();double used=(p.TotalProcessorTime-cpu).TotalMilliseconds;
  if(!GetProcessIoCounters(p.Handle,out last))throw new Exception("io after");
  var text=Text();var sizes=text.Split('\n').First(x=>x.Contains("고유 할당"));
   var timing=text.Split('\n').FirstOrDefault(x=>x.Contains("일시정지·양보 대기"));
   if(timing!=null)Note("worker "+r+" "+k+" "+(test?"B":"A")+" "+timing.Trim());
  Note(text.Split('\n').First(x=>x.Contains("개 파일"))+" "+sizes+" events="+events.Count);
  if(mode=="eco"){
    if(test){Note(text.Split('\n').First(x=>x.Contains("이 검사만 절전 양보")));if(!text.Contains("EcoQoS 요청 확인"))throw new Exception("policy unverified");}
    else if(text.Contains("이 검사만 절전 양보"))throw new Exception("policy leak");
  }
  if(reference==null)reference=sizes;
  if(!text.Contains("선택 범위 완료 · 4096개 파일 · 제외·누락 0개")||sizes!=reference||!sizes.Contains("논리 0.50 MiB")||events.Count==0)throw new Exception("scan result");
  logData.WriteLine("{0},{1},{2},{3:F3},{4:F3},{5:F3},{6},{7},{8}",r,k,test?"B":"A",timer.Elapsed.TotalMilliseconds,used,peak,last.readBytes-first.readBytes,last.writeBytes-first.writeBytes,String.Join(" ",events.Select(x=>x.ToString("F4"))));logData.Flush();
  Close();Thread.Sleep(150);
 }
 Note("scan pair verified "+reference);
 }
 }finally{foreach(var f in files)f.Dispose();}
 }
 static void Paired(string exe){
 for(int trial=0;trial<15;trial++){
 bool measure=((trial/3+trial%3)%2)!=0;
 if(measure){Start(exe);Click(101);WaitFor(108,10000);}
 Thread.Sleep(1500);
 Workload("pair "+trial);
 if(measure){Click(102);WaitFor(101,5000);Close();}
 Note("대조 순서 "+trial+" 측정 "+measure);
 }
 }
 static void Workload(string mode){
 using(var task=Process.Start(new ProcessStartInfo(Path.GetFullPath("evidence/workload.exe"),mode){UseShellExecute=false,CreateNoWindow=true})){
 if(!task.WaitForExit(48000)){task.Kill();task.WaitForExit();throw new Exception("timeout");}
 if(task.ExitCode!=0||(p!=null&&!p.HasExited&&!Ready(108)))throw new Exception("측정 범위 또는 작업 실패");
 }
 }

 // All tests address only the child created by Start(). The message round trip
 // is a scheduling proxy. No keyboard hooks, focus changes or physical input.
 [DllImport("user32.dll")] static extern IntPtr SendMessageTimeout(IntPtr h,uint m,IntPtr wp,IntPtr lp,int flags,uint timeout,out IntPtr result);
 static void Study(bool longRun){
 Click(118);Click(122);WaitFor(124,3000);
 Thread.Sleep(8800);Click(122);WaitFor(126,3000);
 if(!Text().Contains("조치 전")&&!Text().Contains("조치 표시"))throw new Exception("study");
 if(!longRun){
 // Trigger a mark 2.5 seconds into a normal four-second interval. A stale
 // pre-wait timestamp falsely reports a late wakeup in this case.
 Thread.Sleep(1800);
 SendMessage(GetDlgItem(w,126),12,IntPtr.Zero,"NaN 10 4 3");Click(124);
 if(!Text().Contains("양수 네 개"))throw new Exception("validation");
 SendMessage(GetDlgItem(w,126),12,IntPtr.Zero,"12 100 80 5");Click(124);
 if(!Text().Contains("8.33건/초"))throw new Exception("manual input");
 Click(119);if(!Text().Contains("조치 시점을"))throw new Exception("baseline");
 Click(120);Click(121);Snap("study");
 Thread.Sleep(10500);
 if(!Text().Contains("직후  +"))throw new Exception("immediate");
 Click(123);
 SendMessage(GetDlgItem(w,126),12,IntPtr.Zero,"13 100");Click(124);Click(121);
 if(!Text().Contains("악화 잔존 후보"))throw new Exception("rollback check");
 Click(106);Click(123);Click(123);Thread.Sleep(3300);
 if(!Text().Contains("공백 0개"))throw new Exception("mark interference "+String.Join(" ",Text().Split('\n').Take(3)));
 Note(Text().Split('\n')[1]);
 Click(121);Click(124);if(!Text().Contains("8.33건/초"))throw new Exception("lost result");return;
 }
 // Closed file scope. Return exactly the same page data to all requests.
 using(var file=new FileStream(Path.Combine(output,"own-cache.bin"),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None,65536,FileOptions.DeleteOnClose))
 using(var meter=Process.GetCurrentProcess()){
 const int size=16*1048576;
 var buffer=new byte[65536];new Random(27).NextBytes(buffer);
 for(int i=0;i<size;i+=buffer.Length)file.Write(buffer,0,buffer.Length);
 file.Flush();
 IntPtr cache=IntPtr.Zero;
 try{
 var sw=new Stopwatch();long expected=0;
 foreach(var target in new[]{-2,-1,0,60,300,600}){
 if(target==0){Click(119);if(!Text().Contains("조치 시점을"))throw new Exception("missing baseline");sw.Start();Marshal.FreeHGlobal(cache);cache=IntPtr.Zero;}
 if(target>0)Thread.Sleep(Math.Max(0,target*1000-(int)sw.ElapsedMilliseconds));
 if(sw.ElapsedMilliseconds>target*1000+5000&&target>=0)throw new Exception("clock drift");
 var time=sw.Elapsed.TotalSeconds;
 meter.Refresh();long before=meter.PrivateMemorySize64;
 var timer=Stopwatch.StartNew();long bytes=0;long value=0;
 if(cache==IntPtr.Zero){
 cache=Marshal.AllocHGlobal(size);file.Position=0;
 while(bytes<size){int got=file.Read(buffer,0,buffer.Length);if(got==0)throw new EndOfStreamException();Marshal.Copy(buffer,0,IntPtr.Add(cache,(int)bytes),got);bytes+=got;}
 }
 var load=timer.Elapsed.TotalMilliseconds;
 for(int pass=0;pass<32;pass++)for(int j=0;j<size;j+=4096)value+=Marshal.ReadByte(cache,j+pass);
 var done=timer.Elapsed.TotalMilliseconds;
 if(target==-2){expected=value;continue;}
 if(value!=expected)throw new Exception("result mismatch");
 var events=new List<double>();
 for(int i=0;i<100;i++){
 IntPtr reply;long stamp=Stopwatch.GetTimestamp();
 if(SendMessageTimeout(w,0x000E,IntPtr.Zero,IntPtr.Zero,2,1500,out reply)==IntPtr.Zero||reply==IntPtr.Zero)throw new Exception("own WM_GETTEXTLENGTH");
 events.Add((Stopwatch.GetTimestamp()-stamp)*1000.0/Stopwatch.Frequency);Thread.Sleep(3);
 }
 events.Sort();meter.Refresh();
 Note(String.Format("cache {0} elapsed {1:F3} private {2:F2}/{3:F2} MiB logical {4} B refill {5:F3} ms done {6:F3} ms passes/s {7:F1} p95 {8:F4} ms n=100 check {9}",target,time,before/1048576.0,meter.PrivateMemorySize64/1048576.0,bytes,load,done,32000/done,events[94],value));
 }
 Thread.Sleep(7000);
 var report=Text();Note(report);Snap("durability");
 if(!new[]{"전  -","직후  +","1분  +","5분  +","10분  +"}.All(report.Contains)||!report.Contains("효과 미확인"))throw new Exception("checkpoint missing");
 }finally{if(cache!=IntPtr.Zero)Marshal.FreeHGlobal(cache);}
 }
 }
 static void Hour(){
 Click(118);var timer=Stopwatch.StartNew();Note("관찰 시작 "+DateTime.UtcNow.ToString("o"));
 Click(123);WaitFor(124,3000);
 Measure("60분 관찰",3600,n=>{
 if(n%600==120){Click(120);WaitFor(123,3000);Click(106);WaitFor(124,3000);}
 if(n%600==180)ShowWindow(w,6);
 if(n%600==200)ShowWindow(w,9);
 if(n%600==240)Click(123);
 if(n%300==0){p.Refresh();Note("경과 "+timer.Elapsed.TotalSeconds+" 핸들 "+p.HandleCount+" 스레드 "+p.Threads.Count+" GDI "+GetGuiResources(p.Handle,0)+" USER "+GetGuiResources(p.Handle,1)+" "+Text().Split('\n')[1]);}
 });
 var end=Stopwatch.StartNew();
 while(!Text().Contains("관찰 종료")){if(end.ElapsedMilliseconds>12000)throw new Exception("watch did not stop"); Thread.Sleep(100);}
 Note("관찰 종료 "+DateTime.UtcNow.ToString("o")+" QPC "+timer.Elapsed.TotalSeconds);
 Note(String.Join(" ",Text().Split('\n').Take(3)));
 if(!Text().Contains("표시 6회"))throw new Exception("lost mark");
 }
 static void Soak(){
 Click(118);
 for(int i=1;i<=2;i++){
 Note("관찰 시작 "+DateTime.UtcNow.ToString("o"));
 Click(122);WaitFor(124,3000);
 Measure("관찰"+i,1800,n=>{
 if(n%600==120){Click(120);WaitFor(123,3000);Click(106);WaitFor(124,3000);}
 if(n%600==180){ShowWindow(w,6);}
 if(n%600==200){ShowWindow(w,9);}
 if(n%600==240){Click(123);}
 if(n%300==0){p.Refresh();Note("핸들 "+p.HandleCount+" 스레드 "+p.Threads.Count+" GDI "+GetGuiResources(p.Handle,0)+" USER "+GetGuiResources(p.Handle,1));}});
 var grace=Stopwatch.StartNew();while(!Text().Contains("관찰 종료")&&Ready(124)){if(grace.ElapsedMilliseconds>12000)throw new Exception("watch timeout");Thread.Sleep(200);}Note("관찰 종료 "+DateTime.UtcNow.ToString("o"));
 Note(Text().Split('\n')[1]);
 }
 }
 static void Design(){
 Thread.Sleep(1400);Measure("유휴",8,i=>{});
 Board("01-home",new[]{101,110,113,118});NewPages();
 PostEnter(101);WaitFor(108,10000);Thread.Sleep(2600);
 PostEnter(108);Thread.Sleep(6000);PostEnter(108);Thread.Sleep(6500);
 Board("02-active",new[]{102,108});
 Measure("측정 중간",30,i=>{});
 WaitFor(103,55000);
 Board("03-result",new[]{107,101,103,104,105});
 Click(103);Board("05-reason",new[]{106,109,111,110});Click(110);WaitFor(117,60000);
 Board("04-detail",new[]{106,112,117});
 PostEnter(117);WaitFor(109,2000);
 if(!Text().Contains("조회 완료"))throw new Exception("상세 본문 실패");
 Click(106);Click(112);
 if(!Text().Contains("ULM"))throw new Exception("안내 누락");
 Board("06-guide",new[]{106,109});
 Click(106);Click(106);Click(111);Board("07-compare",new[]{106,109,119,120,121});Click(119);if(!Text().Contains("평소로 등록"))throw new Exception("personal");Board("16-personal",new[]{106,109,119,120,121});Click(120);if(!Text().Contains("등록하지"))throw new Exception("symptomatic registration");Click(121);
 Click(106);Click(104);WaitFor(109,2000);
 if(!Text().Contains("앱 CPU 상위"))throw new Exception("초 단위 기록 누락");
 Click(106);Click(105);Board("08-share",new[]{106,109,107});
 if(!Text().Contains("Monitor Mode"))throw new Exception("공유 누락");
 Click(106);Click(101);WaitFor(108,8000);Click(102);WaitFor(101,6000);Click(113);
 if(IsWindowEnabled(GetDlgItem(w,114))||IsWindowEnabled(GetDlgItem(w,115))||!Text().Contains("잠겨"))throw new Exception("잠금 실패");
 Board("09-locked",new[]{106,109,114,115});
 Note("기능 이동과 잠금 확인");
 }
 static void Snap(string name,uint flags=3){
 Thread.Sleep(design?55:200);
 Rectangle r;GetClientRect(w,out r);
 using(var bmp=new Bitmap(r.Width,r.Height))
 using(var g=Graphics.FromImage(bmp)){
 var dc=g.GetHdc();
 var ok=PrintWindow(w,dc,flags);
 g.ReleaseHdc(dc);
 if(!ok)throw new Exception("창 캡처 실패");
 bmp.Save(Path.Combine(output,name+".png"),ImageFormat.Png);
 }
 }
 [DllImport("user32.dll")] static extern uint GetGuiResources(IntPtr process,uint flags);
 static bool Ready(int id){return IsWindowVisible(GetDlgItem(w,id))&&IsWindowEnabled(GetDlgItem(w,id));}
 static void Stress(){
 using(var file=new StreamWriter(Path.Combine(output,"cycles.csv"),false,Encoding.UTF8)){
 file.WriteLine("cycle,commit,ws,privateWs,handles,gdi,user,threads");
 for(int n=0;n<=100;n++){
 if(n>0){
 for(int k=0;k<2;k++){Click(101);WaitFor(108,10000);Click(102);WaitFor(101,10000);}
 Click(110);WaitFor(112,60000);Click(117);
 if(!Text().Contains("조회 완료"))throw new Exception("상세 실패");
 Click(106);Click(106);WaitFor(101,5000);
 }
 Thread.Sleep(150);p.Refresh();
 var line=String.Format("{0},{1:F3},{2:F3},{3:F3},{4},{5},{6},{7}",n,p.PrivateMemorySize64/1048576.0,p.WorkingSet64/1048576.0,privateWs.NextValue()/1048576.0,p.HandleCount,GetGuiResources(p.Handle,0),GetGuiResources(p.Handle,1),p.Threads.Count);
 file.WriteLine(line);file.Flush();
 if(n<=2||n%10==0)Note(line);
 }
 }
 }
 static void WaitFor(int id,int limit){
 var sw=Stopwatch.StartNew();
 while(!IsWindowVisible(GetDlgItem(w,id))||!IsWindowEnabled(GetDlgItem(w,id))){
 if(sw.ElapsedMilliseconds>limit || p.HasExited)throw new Exception("버튼 대기 실패 "+id);
 Thread.Sleep(10);
 }
 }
 static void Click(int id){
 WaitFor(id,5000);
 uint pid;
 if(GetWindowThreadProcessId(w,out pid)==0||pid!=p.Id)throw new Exception("시험 창 불일치");
 SendMessage(w,0x111,(IntPtr)id,GetDlgItem(w,id));
 }
 static string Text(){
 var sb=new StringBuilder(512000);
 int len=SendMessage(GetDlgItem(w,109),13,sb.Capacity,sb);
 if(len==0)throw new Exception("텍스트 없음");
 return sb.ToString();
 }
 static PerformanceCounter Counter(string cat,string key,string instance){
 return new PerformanceCounter(cat,key,instance,true);
 }
 static PerformanceCounter privateWs;
 static void Start(string exe){
 var si=new ProcessStartInfo(exe){UseShellExecute=false};
 if(argsCycles)si.EnvironmentVariables["BOOST_TEST_NO_VM"]="1";if(design)si.EnvironmentVariables["BOOST_LAYOUT_TEST"]="1";
 var sw=Stopwatch.StartNew();
 if(p!=null && p.HasExited)p.Dispose();
 w=IntPtr.Zero;
 p=Process.Start(si);var spawned=sw.Elapsed.TotalMilliseconds;
 if(!p.WaitForInputIdle(8000))throw new Exception("창 응답 지연");
 var idle=sw.Elapsed.TotalMilliseconds;do{p.Refresh();w=p.MainWindowHandle;if(sw.ElapsedMilliseconds>9000)throw new Exception("창 없음");}while(w==IntPtr.Zero);
 WaitFor(101,2000);
 Note("첫 버튼 준비 ms "+sw.Elapsed.TotalMilliseconds.ToString("F1")+"  DPI "+GetDpiForWindow(w)+" · 생성 "+spawned.ToString("F1")+" 입력대기 "+idle.ToString("F1"));
 var instance=new PerformanceCounterCategory("Process").GetInstanceNames().First(n=>(n==p.ProcessName||n.StartsWith(p.ProcessName+"#"))&&Counter("Process","ID Process",n).RawValue==p.Id);
 privateWs=Counter("Process","Working Set - Private",instance);
 }
 static void Close(){
 if(privateWs!=null){privateWs.Dispose();privateWs=null;}
 if(p!=null && !p.HasExited){uint pid;
 if(w==IntPtr.Zero||GetWindowThreadProcessId(w,out pid)==0||pid!=p.Id||!PostMessage(w,16,IntPtr.Zero,IntPtr.Zero))throw new Exception("시험 창 닫기 요청 실패");if(!p.WaitForExit(6000))throw new Exception("정상 종료 실패");Note("종료 코드 "+p.ExitCode);if(p.ExitCode!=0)throw new Exception("정상 종료 코드 아님");}
 }
 static void Measure(string phase,int samples,Action<int> tick){
 var mem=new List<double>();var ws=new List<double>();var priv=new List<double>();var endpoints=new List<int>();
 Io a,b;
 if(!GetProcessIoCounters(p.Handle,out a))throw new Exception("입출력 조회 실패");
 p.Refresh();
 var meter=Process.GetCurrentProcess();
 var meterCpu=meter.TotalProcessorTime;
 var cpu=p.TotalProcessorTime;
 var sw=Stopwatch.StartNew();
 for(int i=1;i<=samples;i++){
 Thread.Sleep(Math.Max(0,i*1000-(int)sw.ElapsedMilliseconds));
 tick(i);
 p.Refresh();
 mem.Add(p.PrivateMemorySize64/1048576.0);ws.Add(p.WorkingSet64/1048576.0);priv.Add(privateWs.NextValue()/1048576.0);
 endpoints.Add(Endpoints());
 }
 p.Refresh();
 double ratio=(p.TotalProcessorTime-cpu).TotalSeconds/sw.Elapsed.TotalSeconds/Environment.ProcessorCount*100;
 meter.Refresh();
 Note("검증기 CPU "+((meter.TotalProcessorTime-meterCpu).TotalSeconds/sw.Elapsed.TotalSeconds/Environment.ProcessorCount*100).ToString("F4")+"% 상주 MiB "+(meter.WorkingSet64/1048576.0).ToString("F2"));meter.Dispose();
 if(!GetProcessIoCounters(p.Handle,out b))throw new Exception("입출력 조회 실패");
 Note(String.Format("{0} {1:F3}초 {2}개  CPU {3:F4}%  전용 바이트 {4:F2} MiB  상주 {5:F2} MiB  전용 상주 {6:F2} MiB (최대 {7:F2})  읽기/쓰기 {8}/{9} B  TCP/UDP 소켓 {10}~{11}",phase,sw.Elapsed.TotalSeconds,samples,ratio,mem.Average(),ws.Average(),priv.Average(),priv.Max(),b.readBytes-a.readBytes,b.writeBytes-a.writeBytes,endpoints.Min(),endpoints.Max()));
 }
 static void Full(bool marks){
 Thread.Sleep(1500);Snap("home");Thread.Sleep(500);
 Measure("유휴",60,i=>{});
 var nics=new PerformanceCounterCategory("Network Interface").GetInstanceNames();
 var refs=new List<PerformanceCounter>{
 Counter("Processor","% Processor Time","_Total"),Counter("Memory","Available MBytes",""),Counter("Memory","Committed Bytes",""),Counter("Memory","Commit Limit",""),Counter("PhysicalDisk","Avg. Disk sec/Transfer","_Total"),Counter("PhysicalDisk","Disk Transfers/sec","_Total"),Counter("Memory","Pages Input/sec",""),Counter("Memory","Pages Output/sec","")};
 if(nics.Length==1){refs.Add(Counter("Network Interface","Bytes Received/sec",nics[0]));refs.Add(Counter("Network Interface","Bytes Sent/sec",nics[0]));}
 foreach(var c in refs)c.NextValue();
 Thread.Sleep(1000);
 Click(101);WaitFor(108,10000);
 using(var file=new StreamWriter(Path.Combine(output,"counter.csv"),false,Encoding.UTF8)){
 file.WriteLine("UTC,초,CPU,가용MiB,커밋B,한도B,지연초,초당IO,페이지입력,페이지출력"+(nics.Length==1?",수신Bps,송신Bps":""));
 foreach(var c in refs)c.NextValue();
 Measure("측정",60,i=>{
 var time=DateTime.UtcNow.ToString("o");
 var values=refs.Select(c=>c.NextValue().ToString("R")).ToArray();
 file.WriteLine(time+","+i+","+String.Join(",",values));file.Flush();
 if(marks && (i==2||i==4||i==32||i==59))Click(108);
 if(i==12)Snap("measuring");
 });
 }
 WaitFor(103,10000);Snap("result");
 Click(103);Snap("why");File.WriteAllText(Path.Combine(output,"why.txt"),Text());
 Click(111);Snap("compare");if(!Text().Contains("세 회차") && !Text().Contains("최근 3회"))throw new Exception("회차 비교 실패");Click(106);Click(104);
 var raw=Text();
 // 로컬 기록의 앱 이름은 시험 산출물에 남기지 않는다.
 var safe=raw.Replace("\r","").Split('\n').Where(x=>!x.StartsWith("   ")).ToArray();
 File.WriteAllLines(Path.Combine(output,"timeline.txt"),safe);
 Click(106);Click(105);Snap("share");
 var summary=Text();Note(summary);
 if(summary.Contains("TEST-별칭"))throw new Exception("별칭 노출");
 if(summary.Contains(".exe") || summary.Contains(Environment.UserName) || summary.Contains(Environment.MachineName) || summary.Contains(@":\"))throw new Exception("공유 요약 개인 정보 검토 필요");
 File.WriteAllText(Path.Combine(output,"share.txt"),summary);
 if(marks){
 var folder=Path.GetDirectoryName(p.MainModule.FileName);
 var before=Directory.GetFiles(folder,"Boost-summary-*.txt");
 Click(106);
 Click(107);Thread.Sleep(800);
 var saved=Directory.GetFiles(folder,"Boost-summary-*.txt").Except(before).Single();
 if(File.ReadAllText(saved)!=summary)throw new Exception("미리보기와 저장 내용 불일치");
 Note("결과 화면 직접 저장과 공유 미리보기 대조 성공");
 Click(105);
 }
 Click(106);Click(101);WaitFor(108,5000);Click(102);WaitFor(101,5000);Note("다시 측정과 중단 확인");
 }
 static int Main(string[] args){int result=Run(args);return Environment.ExitCode!=0?Environment.ExitCode:result;}
 static int Run(string[] args){
 if(args.Length!=3||!"locked keys minimized host earlyback signals design marks none isolated cycles starts quick exercise admission three personal pages soak hour study durability M1 Mdev1 M2 M3 scan large paired scan-pair scan3 eco wake storage-edge scale-probe scale".Split(' ').Contains(args[2]))return 2;
SetProcessDpiAwarenessContext(new IntPtr(-4));
 Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
 output=Path.GetFullPath(args[0]);
 if(!output.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||Directory.Exists(output)||!Path.GetFullPath(args[1]).StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase))return 2;
 for(var parent=new DirectoryInfo(output).Parent;parent!=null;parent=parent.Parent)if(parent.Exists&&(parent.Attributes&FileAttributes.ReparsePoint)!=0)return 2;
 Directory.CreateDirectory(output);
 var exe=Path.GetFullPath(args[1]);
 using(log=new StreamWriter(Path.Combine(output,"run.txt"),false,Encoding.UTF8)){
 try{
 Note(DateTime.UtcNow.ToString("o")+"  논리 CPU "+Environment.ProcessorCount);
 if(args[2]=="scan-pair"||args[2]=="scan3"||args[2]=="eco"||args[2]=="wake"){PairScan(exe,args[2]);return 0;}
 if(args[2]=="paired"){Paired(exe);return 0;}
 argsCycles=args[2]=="cycles";design=args[2]=="design";Start(exe);
 if(args[2]=="exercise"||args[2]=="admission"){Exercise(args[2]=="admission");}
 else if(args[2]=="storage-edge"){StorageEdge();}
 else if(args[2]=="scale-probe"||args[2]=="scale"){ScaleTest(args[2]=="scale"?100000:256);}
 else if(args[2]=="scan"||args[2]=="M3"||args[2]=="large"){ScanTest(args[2]=="M3",args[2]=="large"?10000:1000);}else if(args[2]=="M1"||args[2]=="Mdev1"||args[2]=="M2"){
 Click(101);WaitFor(108,15000);Thread.Sleep(1500);
 Workload(args[2]);
 Click(102);WaitFor(101,10000);
 }else if(args[2]=="hour"){Hour();}else if(args[2]=="study"||args[2]=="durability"){Study(args[2]=="durability");}else if(design){Design();}else if(args[2]=="pages"){NewPages();}else if(args[2]=="soak"){Soak();}
 else if(args[2]=="cycles"){
 Stress();
 }else if(args[2]=="earlyback"){
 Click(110);Click(106);WaitFor(101,3000);Click(110);WaitFor(112,60000);Click(117);
 if(!Text().Contains("조회 완료"))throw new Exception("상세 재진입 실패");
 Click(106);Click(106);Click(101);WaitFor(108,10000);ShowWindow(w,6);
 Thread.Sleep(500);ShowWindow(w,9);WaitFor(108,3000);
 Note("조회 중 돌아가기, 상세 재진입과 측정 중 최소화·복원 확인");
 }else if(args[2]=="signals"){
 Click(101);WaitFor(108,10000);Thread.Sleep(1900);
 ShowWindow(w,6);
 if(SendMessage(w,0x218,(IntPtr)18,IntPtr.Zero)==IntPtr.Zero)throw new Exception("모의 전원 알림 거부");
 Thread.Sleep(3000);SendMessage(w,0x219,(IntPtr)7,IntPtr.Zero);
 Thread.Sleep(3000);ShowWindow(w,9);
 WaitFor(103,70000);Click(105);
 Note(Text());if(!System.Text.RegularExpressions.Regex.IsMatch(Text(),@"측정 공백 ([2-9]|\d{2})개")||!Text().Contains("중간에 끊겼어요"))throw new Exception("공백 누락");
 Note("최소화·복원, 모의 절전 복귀와 장치 변경 알림 구간 제외 확인");
 }else if(args[2]=="locked"){
 Click(113);Snap("locked");
 if(IsWindowEnabled(GetDlgItem(w,114))||IsWindowEnabled(GetDlgItem(w,115))||!Text().Contains("잠겨"))throw new Exception("배포 잠금 실패");
 Note("실제 적용 및 복구 잠금 확인");
 }else if(args[2]=="isolated"){
 Click(113);
 if(!Text().Contains("격리 연습용"))throw new Exception("격리 전용 시험");
 Click(114);Click(106);
 if(!IsWindowEnabled(GetDlgItem(w,114)))throw new Exception("취소 실패");
 Click(114);Snap("preview");Click(116);
 if(!Text().Contains("확인했습니다")||!IsWindowEnabled(GetDlgItem(w,115)))throw new Exception("격리 적용 확인 실패");
 Close();Start(exe);Click(113);
 if(!Text().Contains("격리 연습용"))throw new Exception("격리 전용 시험");
 Click(115);Click(116);
 if(!Text().Contains("확인했습니다")||!IsWindowEnabled(GetDlgItem(w,114)))throw new Exception("복구 실패");
 Note("격리 한 건 승인·취소·재실행·복구 확인");
 }else if(args[2]=="host"){
 Click(110);
 var sw=Stopwatch.StartNew();
 long peak=0, tree=0;double maxPrivate=0;
 while(!Ready(112)){
 if(sw.Elapsed.TotalSeconds>50)throw new Exception("상세 조회 시간 초과");
 p.Refresh();maxPrivate=Math.Max(maxPrivate,privateWs.NextValue()/1048576.0);peak=Math.Max(peak,p.WorkingSet64);tree=Math.Max(tree,TreeMemory());Thread.Sleep(100);
 }
 Snap("host");Click(117);var detail=Text();
 if(!detail.Contains("조회 완료"))throw new Exception("상세 조회 실패");
 // 앱 이름이 보이는 본문을 캡처하지 않는다.
 foreach(var entry in peaks)Note("개별 최대 상주 MiB "+entry.Key+" "+(entry.Value/1048576.0).ToString("F2"));
 Note("상세 전용 상주 최대 MiB "+maxPrivate);Note("본체와 자식 프로세스 합산 최대 상주 MiB "+tree/1048576.0);Note("상세 조회 ms "+sw.ElapsedMilliseconds+"  본체 상주 최대 MiB "+peak/1048576.0);
 var safeIndex=detail.IndexOf("■ Windows 메모리");
 if(safeIndex<0)throw new Exception("메모리 조회 실패");
 Note("메모리와 VM 요약 존재 확인");
 foreach(var entry in detail.Split('\n')){
 var m=System.Text.RegularExpressions.Regex.Match(entry,@"^(?:설정 확인 \d+대 합계 +\d+ vCPU · \d+ MiB|호스트 VM 프로세스 \d+개|비페이징 풀 [0-9., ]+ +상주 페이징 풀 [0-9., ]+ +시스템 캐시 상주 [0-9., ]+|커널 코드 상주 [0-9., ]+ +드라이버 상주 [0-9., ]+)");
 if(m.Success)Note(m.Value);
 }
 Click(112);Snap("guide");
 if(!Text().Contains("ULM")||!Text().Contains("VBS"))throw new Exception("VMware 설명 실패");
 Click(106);Click(106);Click(106);WaitFor(101,5000);
 }else if(args[2]=="keys"||args[2]=="minimized"){
 if(args[2]=="minimized"){
 ShowWindow(w,6);
 Thread.Sleep(300);
 }
 PostEnter(101);
 WaitFor(108,6000);Thread.Sleep(150);
 PostEnter(108);
 var timer=Stopwatch.StartNew();
 for(;;){
 p.Refresh();
 var title=new StringBuilder(256);
 SendMessage(w,13,title.Capacity,title);
 if(title.ToString().Contains("표시 1회"))break;
 if(timer.ElapsedMilliseconds>3000)throw new Exception("키보드 표시 실패");
 Thread.Sleep(25);
 }
 Note("표시 확인 ms "+timer.ElapsedMilliseconds);
 PostMessage(GetDlgItem(w,108),256,(IntPtr)9,IntPtr.Zero);
 PostMessage(GetDlgItem(w,108),256,(IntPtr)27,IntPtr.Zero);
 WaitFor(101,6000);Note("Enter 시작·표시와 Esc 중단 확인");
 }else if(args[2]=="personal"){
 for(int round=1;round<=4;round++){
 Click(101);WaitFor(108,10000);Thread.Sleep(59000);WaitFor(103,15000);Click(103);Click(111);
 if(round<4){
 Click(120);Note(Text());
 if(!Text().Contains("등록했어요"))throw new Exception("not eligible");
 Click(120);if(!Text().Contains("이미 등록"))throw new Exception("duplicate");
 }else{
 Click(119);Note(Text());
 if(!Text().Contains("비교 대상 3회")||!Text().Contains("CPU 평균 %"))throw new Exception("unmatched sessions");
 Snap("range");Click(119);if(!Text().Contains("유효 60개"))throw new Exception("range back");Click(121);
 if(!Text().Contains("비교 대상 0회")||Text().Contains("CPU 평균 %"))throw new Exception("clear reference");
 }
 Click(106);
 }
 }else if(args[2]=="three"){
 for(int round=1;round<=3;round++){
 Click(101);WaitFor(108,10000);Thread.Sleep(59000);
 WaitFor(103,15000);Click(103);Click(111);
 string details=Text();
 if(!details.Contains(round+"회   ") || details.Split(new[]{"유효 60개"},StringSplitOptions.None).Length!=round+1)throw new Exception("회차 수 또는 표본 누락");
 if((round==3)!=details.Contains("효과 판정 보류"))throw new Exception("비교 조건 확인 필요");
 Note(details);Snap("compare"+round);
 if(round<3){Click(120);Note(Text().Split('\n')[0]);}
 if(round==3){
 var field=GetDlgItem(w,109);
 var lines=SendMessage(field,0xBA,IntPtr.Zero,IntPtr.Zero).ToInt32();
 Note("비교 창 표시 줄 수 "+lines);
 if(lines<16)throw new Exception("비교 줄 누락");
 Thread.Sleep(800);
 Snap("compare-client",1);
 Snap("compare-full");
 SendMessage(field,0xB6,IntPtr.Zero,(IntPtr)3);
 Snap("compare-scroll",1);
 }
 Click(106);
 }
 }else if(args[2]=="quick"){
 Thread.Sleep(1500);Snap("home");Click(101);WaitFor(108,10000);Click(108);Snap("measuring");Click(102);WaitFor(101,5000);Snap("cancel");Click(101);WaitFor(108,10000);
 }else if(args[2]=="starts"){
 for(int i=0;i<6;i++){Close();Start(exe);}
 }else Full(args[2]=="marks");
 return 0;
 }catch(Exception e){Note(e.ToString());return 1;}
 finally{try{Close();}catch(Exception e){Note(e.ToString());if(p!=null&&!p.HasExited){p.Kill();p.WaitForExit(5000);} Environment.ExitCode=3;}}
 }
 }
}
