// Compile with CheckWindow.cs and /main:Admission. No user desktop input.
using System;
using System.Diagnostics;
using System.Threading;
using System.IO;
using System.Globalization;
using System.Text;
using System.Text.RegularExpressions;
using System.Linq;
using System.Collections.Generic;
using System.Security.Cryptography;

class Admission {
 public static int Main(string[] args) {
    if(args.Length!=1)return 2;
    return CheckWindow.Trial(args[0]);
 }
}

partial class CheckWindow {
 static void Verify(string artifact,string phase,string cwd){
    using(var child=Process.Start(new ProcessStartInfo(artifact,phase+" check"){
        WorkingDirectory=cwd,UseShellExecute=false,CreateNoWindow=true
    })){
        if(!child.WaitForExit(12000)||child.ExitCode!=37)throw new Exception("fixture verification");
    }
 }
 static string HashFile(string file){
    using(var sha=SHA256.Create())
    using(var stream=File.OpenRead(file))return BitConverter.ToString(sha.ComputeHash(stream)).Replace("-","");
 }
 static double Elapsed(long start){return 1000.0*(Stopwatch.GetTimestamp()-start)/Stopwatch.Frequency;}
 static string Times(IEnumerable<double> samples){return string.Join(" ",samples.Select(x=>x.ToString("F5")));}
 static void Sample(List<double> events){
    uint pid;IntPtr n;
    if(GetWindowThreadProcessId(w,out pid)==0||pid!=p.Id)throw new Exception("window");
    var t=Stopwatch.GetTimestamp();
    if(SendMessageTimeout(w,14,IntPtr.Zero,IntPtr.Zero,2,1000,out n)==IntPtr.Zero||n==IntPtr.Zero)throw new Exception("unanswered message");
    events.Add(Elapsed(t));
 }
 public static int Trial(string leaf){
    Thread.CurrentThread.CurrentCulture=CultureInfo.InvariantCulture;
    output=Path.GetFullPath(leaf);
    var folder=new DirectoryInfo(output);
    var evidence=Path.GetFullPath("evidence");
    if(!Regex.IsMatch(folder.Name,"^[0-5][AB]$")||!Regex.IsMatch(folder.Parent.Name,"^m7-[a-f0-9]{32}$")||
        folder.Parent.Parent.FullName!=evidence||!evidence.StartsWith(@"C:\",StringComparison.OrdinalIgnoreCase)||
        folder.GetFileSystemInfos().Length!=0||Environment.GetEnvironmentVariable("BOOST_REV")!="next")return 3;
    var root=Path.Combine(folder.Parent.FullName,"project");
    var binary=Path.Combine(root,@"target\boost-build\debug\HackNyangBoost.exe");
    foreach(var path in new[]{output,Path.GetDirectoryName(binary)})
        for(var d=new DirectoryInfo(path);d!=null;d=d.Parent)if((d.Attributes&FileAttributes.ReparsePoint)!=0)return 4;
    string mode=folder.Name.Substring(1);
    bool wait=mode=="B";
    using(log=new StreamWriter(new FileStream(Path.Combine(output,"run.txt"),FileMode.CreateNew))){
      try{
        SetProcessDpiAwarenessContext(new IntPtr(-4));
        string before=HashFile(binary);
        Verify(binary,"base",Directory.CreateDirectory(Path.Combine(output,"baseline")).FullName);
        Start(Path.GetFullPath(@"target\release\HackNyangBoost.exe"));
        Click(118);Click(121);WaitFor(124,3000);
        Thread.Sleep(20000);
        Click(129);WaitFor(130,3000);Click(119);
        if(wait)Click(121);
        SendMessage(GetDlgItem(w,130),12,IntPtr.Zero,root);
        Click(120);WaitFor(123,3000);
        if(!Text().Contains(root)||!Text().Contains("cargo build --offline --locked --jobs 1"))throw new Exception("plan");
        long observed=0;
        var service=new List<double>();var ui=new List<double>();var tail=new List<double>();
        var buf=Enumerable.Repeat((byte)41,1048576).ToArray();
        var read=new byte[4096];string digest;
        using(var f=new FileStream(Path.Combine(output,"probe.bin"),FileMode.CreateNew,FileAccess.ReadWrite,FileShare.None,4096,FileOptions.DeleteOnClose))
        using(var sha=SHA256.Create()){
           f.Write(buf,0,buf.Length);f.Flush();
           // The same 128 short requests queue behind the same chunk of indexing.
           // Both arms start the burst at approval, even if a build never starts.
           ApproveBuild(true,false);
           var sw=Stopwatch.StartNew();
           f.Position=0;
           for(int i=0;i<128;i++){
              long t=Stopwatch.GetTimestamp();
              sha.TransformBlock(buf,0,buf.Length,buf,0);
              f.Position=((i*73)%256)*4096;
              if(f.Read(read,0,4096)!=4096)throw new Exception("request");
              service.Add(Elapsed(t));
              sha.TransformBlock(read,0,read.Length,read,0);
              Sample(ui);
              Thread.Sleep(15);
           }
           sha.TransformFinalBlock(buf,0,0);
           digest=BitConverter.ToString(sha.Hash).Replace("-","");
           while(!Ready(130)){
              if(sw.ElapsedMilliseconds>210000||p.HasExited)throw new Exception("trial timeout");
              Sample(tail);Thread.Sleep(25);
           }
           observed=sw.ElapsedMilliseconds;
        }
        var text=Text();
        var m=Regex.Match(text,@"(즉시|조건부) · 1개 · (.*?) · 대기 (\d+) \+ 실행 (\d+) = (\d+) ms");
        string state,delay="",run="",total="";
        if(m.Success){
           if(m.Groups[1].Value!=(wait?"조건부":"즉시"))throw new Exception("wrong arm");
           state=m.Groups[2].Value=="성공"?"ok":"failed";
           delay=m.Groups[3].Value;run=m.Groups[4].Value;total=m.Groups[5].Value;
        }else if(text.Contains("기한 만료"))state="expired";
        else if(text.Contains("변경")&&text.Contains("전달 후")||text.Contains("여유 확인 실패")||text.Contains("프로젝트 또는 도구 변경")||text.Contains("작업자 준비 실패"))state="blocked";
        else if(text.Contains("대기 후 취소"))state="cancelled";
        else throw new Exception("unclassified");
        if(wait){
           string summary=text.Split('\n').Single(x=>x.StartsWith("조건부 대기 1건"));
           string expected=state=="expired"?"만료 1건":state=="cancelled"?"취소 1건":state=="blocked"?"차단 1건":"작업자 전달 1건";
           if(!summary.Contains(expected))throw new Exception("outcome mismatch");
           Note(summary);
        }else if(text.Contains("조건부 대기 1건"))throw new Exception("denominator");
        string result="",after=File.Exists(binary)?HashFile(binary):"";
        if(state=="ok"){
            if(before==after)throw new Exception("stale binary");
            File.Copy(binary,Path.Combine(output,"fixture.exe"),false);
            Verify(binary,"next",output);result=HashFile(Path.Combine(output,"result.bin"));
        }else if(state!="failed"&&before!=after)throw new Exception("unexpected build");
        using(var csv=new StreamWriter(new FileStream(Path.Combine(output,"trial.csv"),FileMode.CreateNew),Encoding.ASCII)){
           csv.WriteLine(string.Join(",",folder.Name,mode,state,delay,run,total,tail.Count,result,digest,Times(service),Times(ui),before,after,Times(tail),observed.ToString()));
        }
        return 0;
      }catch(Exception e){Note(e.ToString());return 5;}
      finally{Close();}
    }
 }
}
