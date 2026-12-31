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

class CheckWindow {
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
 static bool design;
 static void Board(string page,int[] ids){
 p.Refresh();Note(page+" 상주 MiB "+(p.WorkingSet64/1048576.0).ToString("F2")+" 전용 "+(privateWs.NextValue()/1048576.0).ToString("F2"));
 foreach(int t in new[]{1,2,3,11,12,13}){
 foreach(int dpi in new[]{96,120,144,192}){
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
 Snap(file);
 int clipped=SendMessage(w,0x8052,IntPtr.Zero,IntPtr.Zero).ToInt32();
 if(clipped!=0)throw new Exception("글자 확인 "+file+" 누적 "+clipped);
 }
 }
 SendMessage(w,0x8051,(IntPtr)1,(IntPtr)96);
 Note(page+" 24조건 확인");
 }
 [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr h,out Rectangle r);
 [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr h,ref Point pt);
 static void Design(){
 Thread.Sleep(1400);Measure("유휴",8,i=>{});
 Board("01-home",new[]{101,110,113});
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
 Click(106);Click(106);Click(111);Board("07-compare",new[]{106,109});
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
 SendMessage(GetDlgItem(w,id),0xF5,IntPtr.Zero,IntPtr.Zero);
 }
 static string Text(){
 var sb=new StringBuilder(4000000);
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
 if(design)si.EnvironmentVariables["BOOST_LAYOUT_TEST"]="1";
 var sw=Stopwatch.StartNew();
 p=Process.Start(si);
 if(!p.WaitForInputIdle(5000))throw new Exception("창 응답 지연");
 do{p.Refresh();w=p.MainWindowHandle;if(sw.ElapsedMilliseconds>6000)throw new Exception("창 없음");}while(w==IntPtr.Zero);
 WaitFor(101,2000);
 Note("첫 버튼 준비 ms "+sw.Elapsed.TotalMilliseconds.ToString("F1")+"  DPI "+GetDpiForWindow(w));
 if(Counter("Process","ID Process",p.ProcessName).RawValue!=p.Id)throw new Exception("프로세스 인스턴스 불일치");
 privateWs=Counter("Process","Working Set - Private",p.ProcessName);
 }
 static void Close(){
 if(p!=null && !p.HasExited){p.CloseMainWindow();if(!p.WaitForExit(6000))throw new Exception("정상 종료 실패");Note("종료 코드 "+p.ExitCode);if(p.ExitCode!=0)throw new Exception("정상 종료 코드 아님");}
 }
 static void Measure(string phase,int samples,Action<int> tick){
 var mem=new List<double>();var ws=new List<double>();var priv=new List<double>();var endpoints=new List<int>();
 Io a,b;
 if(!GetProcessIoCounters(p.Handle,out a))throw new Exception("입출력 조회 실패");
 p.Refresh();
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
 if(!GetProcessIoCounters(p.Handle,out b))throw new Exception("입출력 조회 실패");
 Note(String.Format("{0} {1:F3}초 {2}개  CPU {3:F4}%  전용 바이트 {4:F2} MiB  상주 {5:F2} MiB  전용 상주 {6:F2} MiB (최대 {7:F2})  읽기/쓰기 {8}/{9} B  TCP/UDP 소켓 {10}~{11}",phase,sw.Elapsed.TotalSeconds,samples,ratio,mem.Average(),ws.Average(),priv.Average(),priv.Max(),b.readBytes-a.readBytes,b.writeBytes-a.writeBytes,endpoints.Min(),endpoints.Max()));
 }
 static void Full(bool marks){
 Thread.Sleep(1500);Snap("home");Thread.Sleep(500);
 Measure("유휴",8,i=>{});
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
 static int Main(string[] args){
 SetProcessDpiAwarenessContext(new IntPtr(-4));
 Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
 output=Path.GetFullPath(args[0]);
 Directory.CreateDirectory(output);
 var exe=Path.GetFullPath(args[1]);
 using(log=new StreamWriter(Path.Combine(output,"run.txt"),false,Encoding.UTF8)){
 try{
 Note(DateTime.UtcNow.ToString("o")+"  논리 CPU "+Environment.ProcessorCount);
 design=args[2]=="design";Start(exe);
 if(design){Design();}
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
 Note(Text());if(Text().Split(new[]{"| 측정 공백"},StringSplitOptions.None).Length<3||!Text().Contains("중간에 끊겼어요"))throw new Exception("공백 누락");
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
 long peak=0, tree=0;
 while(!Ready(112)){
 if(sw.Elapsed.TotalSeconds>50)throw new Exception("상세 조회 시간 초과");
 p.Refresh();peak=Math.Max(peak,p.WorkingSet64);tree=Math.Max(tree,TreeMemory());Thread.Sleep(100);
 }
 Snap("host");Click(117);var detail=Text();
 if(!detail.Contains("조회 완료"))throw new Exception("상세 조회 실패");
 // 앱 이름이 보이는 본문을 캡처하지 않는다.
 foreach(var entry in peaks)Note("개별 최대 상주 MiB "+entry.Key+" "+(entry.Value/1048576.0).ToString("F2"));
 Note("본체와 자식 프로세스 합산 최대 상주 MiB "+tree/1048576.0);Note("상세 조회 ms "+sw.ElapsedMilliseconds+"  본체 상주 최대 MiB "+peak/1048576.0);
 var safeIndex=detail.IndexOf("■ Windows 메모리");
 if(safeIndex<0)throw new Exception("메모리 조회 실패");
 Note(detail.Substring(safeIndex).Split(new[]{"■ 시작 앱"},StringSplitOptions.None)[0]);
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
 }else if(args[2]=="three"){
 for(int round=1;round<=3;round++){
 Click(101);WaitFor(108,10000);Thread.Sleep(59000);
 WaitFor(103,15000);Click(103);Click(111);
 string details=Text();
 if(!details.Contains(round+"회   ") || details.Split(new[]{"유효 60개"},StringSplitOptions.None).Length!=round+1)throw new Exception("회차 수 또는 표본 누락");
 if((round==3)!=details.Contains("효과 판정 보류"))throw new Exception("비교 조건 확인 필요");
 Note(details);Snap("compare"+round);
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
 for(int i=0;i<4;i++){Close();Start(exe);}
 }else Full(args[2]=="marks");
 return 0;
 }catch(Exception e){Note(e.ToString());return 1;}
 finally{Close();}
 }
 }
}
