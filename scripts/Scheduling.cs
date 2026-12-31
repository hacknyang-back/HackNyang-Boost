// 기존 프로세스에 제한된 조회 핸들만 열어 스케줄링 상태를 독립 확인한다.
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
class Scheduling {
 [StructLayout(LayoutKind.Sequential)] struct Power { public uint version,control,state; }
 [DllImport("kernel32.dll",SetLastError=true)]static extern IntPtr OpenProcess(uint access,bool inherit,int pid);
 [DllImport("kernel32.dll",SetLastError=true)]static extern bool GetProcessInformation(IntPtr h,int cls,ref Power power,int length);
 [DllImport("kernel32.dll",SetLastError=true)]static extern bool GetProcessAffinityMask(IntPtr h,out UIntPtr app,out UIntPtr system);
 [DllImport("kernel32.dll",SetLastError=true)]static extern uint GetPriorityClass(IntPtr h);
 [DllImport("kernel32.dll")]static extern bool CloseHandle(IntPtr h);
 static void Main(){
 Console.WriteLine(DateTime.UtcNow.ToString("o"));
 var all=Process.GetProcessesByName("vmware-vmx");
 Console.WriteLine("VM 호스트 프로세스 {0}개",all.Length);
 foreach(var p in all){
 var h=OpenProcess(0x1000,false,p.Id);
 p.Dispose();
 if(h==IntPtr.Zero){Console.WriteLine("조회 불가 {0}",Marshal.GetLastWin32Error());continue;}
 try {
 var state=new Power{version=1};
 if(GetProcessInformation(h,4,ref state,Marshal.SizeOf(typeof(Power)))){
 Console.WriteLine("전력 제한 제어 마스크 {0}, 상태 마스크 {1}",state.control,state.state);
 Console.WriteLine((state.control&1)==0?"실행 속도 제어가 명시되지 않음":(state.state&1)==0?"실행 속도 제한 해제 명시":"실행 속도 제한 명시");
 } else Console.WriteLine("전력 제한 상태 미확인 {0}",Marshal.GetLastWin32Error());
 UIntPtr app,system;
 if(GetProcessAffinityMask(h,out app,out system))Console.WriteLine("프로세스 CPU 마스크 {0:X}, 시스템 CPU 마스크 {1:X}",app.ToUInt64(),system.ToUInt64());
 else Console.WriteLine("CPU 마스크 미확인 {0}",Marshal.GetLastWin32Error());
 var priority=GetPriorityClass(h);
 Console.WriteLine("우선순위 클래스 {0}",priority==32?"보통":priority==0?"미확인":priority.ToString());
 } finally {CloseHandle(h);}
 }
 }
}
