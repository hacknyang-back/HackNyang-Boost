# Windows PowerShell 5.1. Run from a trusted, full checkout in a new shell.
$ErrorActionPreference='Stop'
$base='83d017e0adda7ac3720ea0a3f1f502b7efca7318'
$repo=(Get-Location).Path
$dest=Join-Path $repo 'evidence\increment04'
if(!$repo.StartsWith('C:\') -or !(Test-Path scripts\Increment.cs) -or (Test-Path -LiteralPath $dest) -or [IO.DriveInfo]::new('C').AvailableFreeSpace -lt 10GB){throw 'Need fresh C workspace and 10 GiB free'}
[void][IO.Directory]::CreateDirectory((Join-Path $repo 'evidence'))
for($d=Get-Item -LiteralPath (Join-Path $repo 'evidence'); $d; $d=$d.Parent){
 if($d.Attributes -band [IO.FileAttributes]::ReparsePoint){throw 'No links'}
}
git clone --no-local --no-tags --single-branch --branch feature/boost-workload-cleaner $repo $dest
if($LASTEXITCODE){throw 'clone'}
git -C $dest switch --detach $base
if($LASTEXITCODE -or (git -C $dest rev-parse HEAD) -ne $base -or (git -C $dest status --porcelain)){throw 'revision'}
$file=Join-Path $dest 'src\main.rs'
$source=[IO.File]::ReadAllText($file).Replace([string][char]13,'')
$probe=@"
fn main() {
    if std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--verify-fixture")) {
        assert_eq!(env!("BOOST_REV"),std::env::var("BOOST_REV").unwrap());
        assert_eq!(model::delta(1,8),Ok(7));
        assert_eq!(diagnose::windows(&[12.,13.]),vec![(2,18)]);
        std::process::exit(37)
    }
"@
[IO.File]::WriteAllText($file,$source.Replace('fn main() {',$probe.Replace([string][char]13,'')),[Text.UTF8Encoding]::new($false))
if((Get-FileHash $file).Hash -ne 'E57B38A67C941476AAB40BFFB9C4A56924599489593E70F5846F549FFEB612E6'){throw 'fixture'}
$env:CARGO_TARGET_DIR=Join-Path $dest 'target'
$env:TEMP=$env:TMP=[IO.Directory]::CreateDirectory((Join-Path $dest 'target\temp')).FullName
$env:CARGO_PROFILE_DEV_DEBUG='0'
$env:CARGO_PROFILE_DEV_CODEGEN_UNITS='1'
$env:CARGO_INCREMENTAL='1'
$env:BOOST_REV='warm'
Push-Location $dest
try {
 cargo build --offline --locked -j1
 if($LASTEXITCODE){throw 'warmup'}
} finally { Pop-Location }
if((git -C $dest status --porcelain) -ne ' M src/main.rs'){throw 'unexpected changes'}
