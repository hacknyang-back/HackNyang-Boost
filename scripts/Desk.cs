// Keep test windows on an independent, non-input desktop. Never switch desktops.
using System;
using System.Runtime.InteropServices;
using System.Linq;
using System.IO;
class Desk {
 [StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]
 struct Startup {public int size; public string reserved,desktop,title;
 public int x,y,w,h,cx,cy,attr,flags; public short show,res;public IntPtr data,input,output,error;}
 struct Handles {public IntPtr process,thread;public int pid,tid;}
 [DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern IntPtr CreateDesktop(string name,IntPtr dev,IntPtr mode,int flags,uint access,IntPtr attr);
 [DllImport("user32.dll")] static extern bool CloseDesktop(IntPtr d);
 [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
 static extern bool CreateProcess(string app,string command,IntPtr pa,IntPtr ta,bool inherit,uint flags,IntPtr env,string dir,ref Startup si,out Handles pi);
 [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(IntPtr p,uint ms);
 [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(IntPtr p,out int code);
 [DllImport("kernel32.dll")] static extern bool CloseHandle(IntPtr h);
 static int Main(string[] args){
 string name="BoostTest"+Guid.NewGuid().ToString("N");
 var d=CreateDesktop(name,IntPtr.Zero,IntPtr.Zero,0,0x1ff,IntPtr.Zero);
 if(d==IntPtr.Zero)throw new System.ComponentModel.Win32Exception();
 try{
 var si=new Startup{size=Marshal.SizeOf(typeof(Startup)),desktop=name};
 Handles h;
 if(!CreateProcess(Path.GetFullPath(args[0]),String.Join(" ",args.Select(x=>"\""+x+"\"")),IntPtr.Zero,IntPtr.Zero,false,0x08000000,IntPtr.Zero,null,ref si,out h))throw new System.ComponentModel.Win32Exception();
 CloseHandle(h.thread);
 int code;
 try{return WaitForSingleObject(h.process,uint.MaxValue)==0&&GetExitCodeProcess(h.process,out code)?code:9;}
 finally{CloseHandle(h.process);}
 }finally{CloseDesktop(d);}
 }
}
