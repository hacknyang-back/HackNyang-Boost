# 내장된 고정 조회만 사용한다. 사용자 문자열은 명령으로 해석하지 않는다.
[Console]::OutputEncoding=[Text.UTF8Encoding]::new($false)
$ErrorActionPreference='Stop'
$WarningPreference='SilentlyContinue'
function Section($name,[scriptblock]$read) {
    ''
    "■ $name"
    try { & $read } catch { '확인 불가 · 조회 실패 또는 접근 제한' }
}
function MiB($bytes) {
    if ($null -eq $bytes) {return '미확인'}
    [math]::Round($bytes/1MB,1)
}
function LocalFile([string]$path) {
    if ($path -notmatch '^[a-zA-Z]:\\' -or $path.Substring(2).Contains(':')) {return $false}
    if ([IO.DriveInfo]::new($path.Substring(0,1)).DriveType -ne 'Fixed') {return $false}
    $p=[IO.Path]::GetFullPath($path)
    while($p) {
        if ([IO.File]::GetAttributes($p) -band [IO.FileAttributes]::ReparsePoint) {return $false}
        $p=[IO.Path]::GetDirectoryName($p)
    }
    $true
}
function ReadKeys($path,$pattern) {
    if (!(LocalFile $path) -or (Get-Item -LiteralPath $path).Length -gt 1MB) { throw '범위 밖' }
    $keys=@{}
    foreach ($line in (Get-Content -LiteralPath $path -Encoding UTF8)) {
        if ($line -match $pattern) {
            $key=$Matches[1]
            if($keys.ContainsKey($key)){throw '키 중복'}
            $keys[$key]=$Matches[2]
        }
    }
    $keys
}
function Feature($x) {
    if($null -eq $x){return '확인 불가'}
    if($x){return '예'}
    '아니요'
}
$sys=[Environment]::SystemDirectory
$cpu=[Environment]::ProcessorCount
"조회 시작  $(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')   ·   별도 시점의 호스트 상태"
Section 'Windows 메모리  ·  MiB' {
    $m=Get-CimInstance Win32_PerfFormattedData_PerfOS_Memory
    "비페이징 풀 $(MiB $m.PoolNonpagedBytes)    상주 페이징 풀 $(MiB $m.PoolPagedResidentBytes)    시스템 캐시 상주 $(MiB $m.SystemCacheResidentBytes)"
    "커널 코드 상주 $(MiB $m.SystemCodeResidentBytes)    드라이버 상주 $(MiB $m.SystemDriverResidentBytes)"
    '공유·캐시가 겹칠 수 있어 Windows 전체 점유량으로 더하지 않습니다.'
    "가용 $($m.AvailableMBytes)    커밋 $(MiB $m.CommittedBytes) / $(MiB $m.CommitLimit)"
    $cs=Get-CimInstance Win32_ComputerSystem -Property HypervisorPresent,AutomaticManagedPagefile
    "페이지 파일 자동 관리  $(Feature $cs.AutomaticManagedPagefile)"
    $files=@(Get-CimInstance Win32_PageFileUsage)
    if(!$files.Count){'활성 페이지 파일이 조회되지 않았습니다.'}
    foreach($f in $files) {"현재 $($f.CurrentUsage) / 할당 $($f.AllocatedBaseSize)    부팅 후 최대 $($f.PeakUsage)"}
}
Section '가상화와 CPU 스케줄링' {
    "하이퍼바이저 실행  $(Feature (Get-CimInstance Win32_ComputerSystem -Property HypervisorPresent).HypervisorPresent)"
    $hf=Get-CimInstance Win32_OptionalFeature -Filter "Name='Microsoft-Hyper-V-All'"
    $hv=switch($hf.InstallState){1{'사용'} 2{'사용 안 함'} 3{'없음'} default{'확인 불가'}}
    "Hyper-V 전체 기능  $hv"
    "실행 대기 스레드  $((Get-CimInstance Win32_PerfFormattedData_PerfOS_System).ProcessorQueueLength)    논리 CPU $cpu"
    $dg=Get-CimInstance -Namespace root\Microsoft\Windows\DeviceGuard -Class Win32_DeviceGuard
    $vbs=switch($dg.VirtualizationBasedSecurityStatus){0{'사용 안 함'} 1{'구성됨 · 미실행'} 2{'실행 중'} default{'미확인'}}
    "VBS  $vbs    메모리 무결성 구성  $(Feature ($dg.SecurityServicesConfigured -contains 2))    실행  $(Feature ($dg.SecurityServicesRunning -contains 2))"
}
Section '물리 저장장치와 볼륨  ·  GiB' {
    $ns='root\Microsoft\Windows\Storage'
    $media=Get-CimInstance -Namespace $ns MSFT_PhysicalDisk
    $parts=Get-CimInstance -Namespace $ns MSFT_Partition
    foreach($d in Get-CimInstance -Namespace $ns MSFT_Disk){
        $match=@($media|Where-Object {$_.UniqueId -and $_.UniqueId -eq $d.UniqueId})
        $kind=if($match.Count -eq 1){switch($match[0].MediaType){4{'SSD'} 3{'HDD'} default{'유형 미확인'}}}else{'매핑 미확인'}
        "디스크 $($d.Number)    $kind    장치 용량 $([math]::Round($d.Size/1GB,1))"
        foreach($p in $parts|Where-Object {$_.DiskNumber -eq $d.Number -and $_.DriveLetter -match '^[A-Z]$'}){
            $vol=[IO.DriveInfo]::new([string]$p.DriveLetter)
            $free=$vol.AvailableFreeSpace
            "  $($vol.Name)    여유 $([math]::Round($free/1GB,2)) / $([math]::Round($vol.TotalSize/1GB,2))    $([math]::Round(100*$free/$vol.TotalSize,1))%"
        }
    }
    '빈 공간은 볼륨 기준입니다. 공간 부족만으로 지연을 판정하지 않습니다.'
}
Section '물리 NIC와 VMnet  ·  누적값' {
    $physical=@(Get-CimInstance -Namespace root/StandardCimv2 MSFT_NetAdapter -Filter 'HardwareInterface=True' -Property InterfaceGuid -ErrorAction SilentlyContinue | ForEach-Object {$_.InterfaceGuid})
    $index=0
    foreach($a in [Net.NetworkInformation.NetworkInterface]::GetAllNetworkInterfaces()){
        if($a.NetworkInterfaceType -eq 'Loopback'){continue}
        $index++
        $label=if($a.Description -match 'VMnet\d+'){ $Matches[0] }elseif($a.Name -match 'VMnet\d+'){$Matches[0]}elseif($physical -contains $a.Id){"물리 연결 $index"}else{"기타 연결 $index"}
        $state=if($a.OperationalStatus -eq 'Up'){'연결'}else{'미연결 또는 미확인'}
        $stats=$a.GetIPStatistics()
        "$label    $state    $([math]::Round($a.Speed/1e6)) Mbps    오류 $($stats.IncomingPacketsWithErrors+$stats.OutgoingPacketsWithErrors)    드롭 $($stats.IncomingPacketsDiscarded+$stats.OutgoingPacketsDiscarded)"
    }
    '여기서 연결 순번은 임시 번호입니다. VMnet의 역할은 이름으로 판정하지 않습니다.'
}
Section '전원 계획과 실행 제한  ·  적용 잠김' {
    $power=Join-Path $sys 'powercfg.exe'
    $plans=@(& $power /list)
    if($LASTEXITCODE -ne 0){throw '조회 실패'}
    foreach($entry in $plans){
        if($entry -match '([a-f0-9-]{36})\s+\((.+)\)\s*(\*)?'){
            $label=if($Matches[3]){'현재'}else{'선택 가능'}
            "T01  $label    $($Matches[2])    $($Matches[1])"
        }
    }
    $reg=Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Power\PowerThrottling' -Name PowerThrottlingOff -ErrorAction SilentlyContinue
    if($reg.PowerThrottlingOff -eq 1){'전역 전력 제한 해제 값 확인 · T11 제외'}
    try { $list=@(& $power /powerthrottling list 2>$null) } catch { $list=@() }
    if($LASTEXITCODE -ne 0 -or !$list.Count){'T11  예외 목록 확인 불가 · 권한 또는 정책 확인 필요'}
    else{'T11  목록 응답 있음 · 대상 경로와 기존 예외의 별도 검증 필요'}
    '기존 계획 변경과 전력 제한 예외 적용은 개별 승인 전까지 잠겨 있습니다.'
}
Section 'VMware Workstation' {
    $vmKey='HKLM:\SOFTWARE\WOW6432Node\VMware, Inc.\VMware Workstation'
    if(!(Test-Path -LiteralPath $vmKey)){$vmKey='HKLM:\SOFTWARE\VMware, Inc.\VMware Workstation'}
    if(!(Test-Path -LiteralPath $vmKey)){'설치 정보 없음 · 일반 PC 진단 유지';return}
    $install=Get-ItemProperty -LiteralPath $vmKey
    "설치 버전  $($install.ProductVersion)"
    $runner=[IO.Path]::GetFullPath((Join-Path $install.InstallPath 'vmrun.exe'))
    $roots=@([Environment]::GetFolderPath('ProgramFiles'),[Environment]::GetFolderPath('ProgramFilesX86'))
    if(!($roots|Where-Object {$runner.StartsWith($_+'\',[StringComparison]::OrdinalIgnoreCase)}) -or !(LocalFile $runner)){throw '경로 제한'}
    $lines=@(& $runner -T ws list 2>$null)
    if($LASTEXITCODE -ne 0 -or $lines[0] -notmatch '^Total running VMs: (\d+)$' -or [int]$Matches[1] -ne ($lines.Count-1)){throw '목록 불일치'}
    "공식 실행 목록  $($lines.Count-1)대"
    $procs=@(Get-CimInstance Win32_Process -Filter "Name='vmware-vmx.exe'" -Property ProcessId,CreationDate,Priority,ExecutablePath)
    "호스트 VM 프로세스 $($procs.Count)개    CIM에서 경로 확인 $(@($procs|Where-Object ExecutablePath).Count)개"
    for($i=1;$i -lt $lines.Count;$i++){
        try {
            $file=$lines[$i]
            if($file -notmatch '\.vmx$'){throw '형식'}
            $dir=[IO.Path]::GetDirectoryName($file)
            $keys=ReadKeys $file '^\s*(numvcpus|memsize|(?:scsi|nvme|ide|sata)\d+:\d+\.(?:fileName|present)|ethernet\d+\.connectionType)\s*=\s*"([^"]+)"'
            $n=if($keys.numvcpus -match '^\d+$'){$keys.numvcpus}else{'미확인'}
            $ram=if($keys.memsize -match '^\d+$'){$keys.memsize}else{'미확인'}
            "VM $i    구성 $n vCPU    $ram MiB    VMX 볼륨 $($file.Substring(0,2))"
            foreach($key in $keys.Keys){
                if($key -like 'ethernet*' -and $keys[$key] -match '^(nat|bridged|hostonly|custom)$'){"  가상 연결  $($keys[$key])"}
                if($key -notlike '*.fileName' -or $keys[$key] -notmatch '\.vmdk$'){continue}
                $slot=$key.Split('.')[0]
                if($keys["$slot.present"] -ne 'TRUE'){continue}
                $name=$keys[$key]
                try{
                    if(![IO.Path]::IsPathRooted($name)){$name=Join-Path $dir $name}
                    if(!(LocalFile $name)){throw '경로'}
                    "  $slot    VMDK 볼륨 $($name.Substring(0,2))    참조 파일 길이 $((Get-Item -LiteralPath $name).Length) 바이트"
                } catch {'  VMDK 위치 또는 크기 확인 불가'}
            }
            try{
                $sd=[IO.Path]::ChangeExtension($file,'.vmsd')
                $meta=ReadKeys $sd '^\s*(snapshot\.numSnapshots)\s*=\s*"(\d+)"'
                if(!$meta.Count){throw '없음'}
                "  VMSD 기록 스냅샷 $($meta['snapshot.numSnapshots'])개 · 체인 검증 전"
            }catch{'  스냅샷 수 확인 불가'}
            try {
                $snapshots=@(& $runner -T ws listSnapshots $file 2>$null)
                if($LASTEXITCODE -ne 0 -or $snapshots[0] -notmatch '^Total snapshots:\s*(\d+)$'){throw '형식'}
                "  공식 목록 스냅샷 $($Matches[1])개 · 단순 개수로 지연을 판정하지 않습니다."
            } catch {'  공식 스냅샷 목록 미확인'}
            $log=Join-Path $dir 'vmware.log'
            if(!(LocalFile $log)){throw '로그 없음'}
            $mode=$null
            $live=$null
            $count=0
            foreach($line in (Get-Content -LiteralPath $log -TotalCount 4000 -Encoding UTF8)){
                if(++$count -gt 4000){break}
                if($line -match '^(\S+Z).*Log for VMware.*pid=(\d+)\b'){
                    $stamp=[datetimeoffset]::Parse($Matches[1])
                    $procId=[int]$Matches[2]
                    $live=$procs|Where-Object {$_.ProcessId -eq $procId -and [math]::Abs(($_.CreationDate.ToUniversalTime()-$stamp.UtcDateTime).TotalSeconds) -lt 120}
                }
                if($line -match 'Monitor Mode:\s*(ULM|CPL0)\b'){$mode=$Matches[1]}
            }
            if(!$mode -or !$live){throw '현재 로그 확인 불가'}
            "  Monitor Mode  $mode    기본 우선순위 $($live.Priority)    PID·생성 시각 대조"
            "@VM $($live.ProcessId) $($live.CreationDate.ToFileTimeUtc())"
        }catch{"  VM $i 세부 정보 일부 미확인 · 구성 또는 현재 로그 연결 불가"}
    }
    '가상 디스크의 참조 파일 크기는 전체 체인 점유량과 다를 수 있습니다. ULM만으로 병목을 확정하지 않습니다.'
}
Section '시작 앱 등록  ·  필요 여부는 사용자 확인' {
    $startup=@(Get-CimInstance Win32_StartupCommand -Property Name,Location)
    "현재 조회된 등록 $($startup.Count)개 · 실제 시작 여부와 영향은 미확인"
    foreach($s in $startup){
        $place=if($s.Location -like 'HKLM*'){'컴퓨터'}elseif($s.Location -like 'HKU*' -or $s.Location -like 'HKCU*'){'사용자'}else{'시작 폴더 등'}
        "$place    $($s.Name -replace '[\r\n]',' ')"
    }
}
Section '프로세스별 전용 상주 / 전용 커밋 / 전체 상주  ·  MiB' {
    $all=@(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object {$_.IDProcess -gt 0})
    foreach($group in '^(chrome|msedge|firefox|brave|opera)(#\d+)?$','^vmware-vmx(#\d+)?$'){
        $label=if($group -like '*vmware*'){'VM 호스트'}else{'브라우저'}
        $apps=@($all | Where-Object {$_.Name -match $group})
        if($apps.Count){
            "$label  $($apps.Count)개    전용 상주 $(MiB ($apps|Measure-Object WorkingSetPrivate -Sum).Sum)    전용 커밋 $(MiB ($apps|Measure-Object PrivateBytes -Sum).Sum)"
        }else{"$label    조회 대상 없음"}
    }
    '전용 커밋 내림차순 · CPU는 별도 시점 전체 기준 · 상주량의 공유 부분은 중복될 수 있습니다.'
    foreach($p in $all|Sort-Object PrivateBytes -Descending){
        "$($p.Name)  [$($p.IDProcess)]    $(MiB $p.WorkingSetPrivate) / $(MiB $p.PrivateBytes) / $(MiB $p.WorkingSet)    CPU $([math]::Round($p.PercentProcessorTime/$cpu,2))%"
    }
}
'조회 완료 · 동시 실행 프로세스, 시작 앱의 필요성과 병목은 별도 확인이 필요합니다.'
