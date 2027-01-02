# Windows PowerShell 5.1, fresh shell at the root of the dedicated worktree.
param([ValidateSet('pilot','AB','BA')][string]$Order='pilot')
$ErrorActionPreference='Stop'
$repo=(Get-Location).Path
if(!$repo.StartsWith('C:\') -or !(Test-Path scripts\Admission.cs) -or [Environment]::ProcessorCount -lt 8){throw 'dedicated C checkout required'}
$root=Join-Path $repo 'evidence'
for($d=Get-Item -LiteralPath $root;$d;$d=$d.Parent){
 if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'links'}
}
$case=Join-Path $root ('m7-'+[guid]::NewGuid().ToString('N'))
[void](New-Item -ItemType Directory -Path $case)
$project=Join-Path $case 'project'
[void](New-Item -ItemType Directory -Path $project)
Write-Output $case
$env:TEMP=$env:TMP=(New-Item -ItemType Directory -Path (Join-Path $case 'tmp')).FullName
$env:CARGO_BUILD_JOBS='1'
$env:CARGO_INCREMENTAL='1'
$env:CARGO_PROFILE_DEV_CODEGEN_UNITS='1'
$env:CARGO_PROFILE_DEV_DEBUG='0'
# Apply the same deterministic link option in both arms of the fixture only.
$env:RUSTFLAGS='-Ctarget-feature=+crt-static -Clink-arg=/Brepro'
$env:CARGO_NET_OFFLINE='true'
$env:RUSTUP_AUTO_INSTALL='0'
$env:RUSTUP_TOOLCHAIN='stable'
function Wait-AdmissionBudget([int]$needed) {
 $streak=0
 for($i=0;$i -lt 180;$i++){
    $cpu=(Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter "Name='_Total'").PercentProcessorTime
    $mem=Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
    $disk=(Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk -Filter "Name='_Total'").CurrentDiskQueueLength
    $grading=@(Get-Process | Where-Object {$_.ProcessName -match 'rescue|grader'}).Count
    $space=[IO.DriveInfo]::new('C').AvailableFreeSpace
    $ok=$null -ne $cpu -and $cpu -le 40 -and $null -ne $disk -and $disk -le 2 -and $mem.AvailableMBytes -ge 6144 -and $mem.CommitLimit -gt 0 -and $mem.CommittedBytes -lt 0.75*$mem.CommitLimit -and $space -ge 10GB -and !$grading
    if($ok){$streak++}else{$streak=0}
    "$([DateTime]::UtcNow.ToString('o')),$cpu,$($mem.AvailableMBytes),$disk,$grading,$streak" | Add-Content -Encoding Ascii -LiteralPath (Join-Path $case 'budget.csv')
    if($streak -ge $needed){return}
    Start-Sleep -Seconds 5
 }
 throw 'No stable window. Keep incomplete block separate.'
}
Wait-AdmissionBudget 13
$base='5f9db475ceff81bd6a055c3e8cdf8f10223e7b41'
$archive=Join-Path $case 'source.zip'
git archive -o $archive $base
if($LASTEXITCODE){throw 'need full history'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
[IO.Compression.ZipFile]::ExtractToDirectory($archive,$project,[Text.Encoding]::UTF8)
$file=Join-Path $project 'src\main.rs'
$source=[IO.File]::ReadAllText($file)
$probe=@"
fn main() {
    let rev=env!("BOOST_REV");
    if std::env::args().nth(1).as_deref()!=Some(rev) {std::process::exit(41);}
    if std::env::args().nth(2).as_deref()==Some("check") {
        use std::io::Write;
        let mut out=std::fs::OpenOptions::new().create_new(true).write(true).open("result.bin").unwrap();
        out.write_all(rev.as_bytes()).unwrap();
        for n in 0u64..4096 {
            let d=model::delta(n,n+n*3).unwrap();
            out.write_all(&d.to_le_bytes()).unwrap();
        }
        assert_eq!(diagnose::windows(&[12.,13.]),vec![(2,18)]);
        std::process::exit(37);
    }
"@
[IO.File]::WriteAllText($file,$source.Replace('fn main() {',$probe),[Text.UTF8Encoding]::new($false))
$target=Join-Path $project 'target\boost-build'
$exe=Join-Path $target 'debug\HackNyangBoost.exe'
$cargo=Join-Path ([Environment]::GetFolderPath('UserProfile')) '.cargo\bin\cargo.exe'
$rounds=if($Order -eq 'pilot'){1}else{6}
for($r=0;$r -lt $rounds;$r++){
 $seq=if(($r%2 -eq 0) -eq ($Order -ne 'BA')){'AB'}else{'BA'}
 foreach($mode in $seq.ToCharArray()){
    Wait-AdmissionBudget 3
    $env:BOOST_REV='base'
    Push-Location $project
    try {
        & $cargo build -q --offline --locked --jobs 1 --target-dir $target
        if($LASTEXITCODE){throw 'baseline build'}
    }finally{Pop-Location}
    $key="$r$mode"
    $out=Join-Path $case $key
    [void](New-Item -ItemType Directory -Path $out)
    $env:BOOST_REV='next'
    Wait-AdmissionBudget 3
    .\evidence\desk.exe evidence\admit.exe $out
    if($LASTEXITCODE){throw "instrumentation $key"}
    Get-Content -Encoding ASCII (Join-Path $out 'trial.csv') | ForEach-Object {($_ -split ','|Select-Object -First 7) -join ','}
 }
}
node scripts/admission.js $case $Order
if($LASTEXITCODE){throw 'audit'}
