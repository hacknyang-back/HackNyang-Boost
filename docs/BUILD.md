# 개발자용 빌드와 시험

Windows 11 x64에서 Rust stable MSVC, Visual Studio 2022 C++ Build Tools, Windows SDK가 필요합니다. 배포 ZIP 사용자는 이 도구가 필요 없습니다.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

기본 결과는 `target\release\HackNyangBoost.exe`입니다. 저장소 설정은 MSVC 런타임을 정적으로 연결합니다. 로컬에 의존성이 준비되면 각 Cargo 명령에서 지원하는 경우 `--offline`을 추가할 수 있습니다.

기본판은 Windows 시스템 설정 쓰기와 사용자 자료 삭제가 잠겨 있습니다. 이 창의 속성과 자체 검사 스레드 선택은 해당 수명에 한정합니다. 명시적으로 승인한 새 빌드는 코드 실행과 파일 쓰기를 수반합니다. 격리 시험은 별도 폴더를 쓰세요. 아래 구성은 시험 파일을 만들고 실제 전원 설정에는 쓰지 않습니다.

```powershell
cargo test --locked --features isolated
cargo build --locked --release --features isolated --target-dir target\practice
```

## 실제 창 검증 · v0.2.0-dev.4

C 드라이브에 있는 격리 작업본에서 Windows PowerShell 5.1을 일반 권한으로 엽니다. 각 명령의 종료 코드를 확인하고 실패하면 해당 결과는 제외합니다. `Desk`가 시험마다 별도 데스크톱을 만들어 그 안에서 생성한 창에만 메시지를 보냅니다. 사용자 데스크톱으로 전환하지 않습니다. 결과 경로는 실행마다 새로 지정하세요. 저장 시험은 해당 빌드 옆에도 요약 한 건을 남깁니다. 시험 로그와 화면은 로컬에서만 확인하세요.

```powershell
New-Item -ItemType Directory -Force .\evidence\tmp | Out-Null
$env:TEMP = $env:TMP = (Resolve-Path .\evidence\tmp).Path
$env:CARGO_BUILD_JOBS = '1'
$csc = "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe"
foreach ($src in 'CheckWindow','Desk','Workload','Quarantine','CompilePair') {
    $name = @{CheckWindow='check'}[$src]
    if (!$name) { $name = $src }
    & $csc /nologo /codepage:65001 /platform:x64 /r:System.Drawing.dll /r:System.Windows.Forms.dll "/out:evidence\$name.exe" "scripts\$src.cs"
    if ($LASTEXITCODE) { throw $src }
}
rustc --edition 2024 scripts\compare.rs -o evidence\compare.exe
if ($LASTEXITCODE) { throw 'compare' }
$exe = '.\target\release\HackNyangBoost.exe'
foreach ($mode in 'starts','locked','keys','minimized','quick','host','earlyback','pages','scan','signals','design','study','marks','none','three','personal','storage-edge') {
    .\evidence\desk.exe evidence\check.exe "evidence\run-$mode" $exe $mode
    if ($LASTEXITCODE) { throw $mode }
}
.\evidence\compare.exe evidence\run-marks
if ($LASTEXITCODE) { throw 'counter comparison' }
.\evidence\desk.exe evidence\check.exe evidence\run-practice .\target\practice\release\HackNyangBoost.exe isolated
if ($LASTEXITCODE) { throw 'practice' }
```

- 영문 Windows 성능 카운터가 필요합니다. 평균과 지연을 같은 구간에서 대조하세요. 디스크는 양쪽 유효 구간에서만 요청량으로 가중합니다. 물리 연결을 하나로 특정할 수 없으면 송수신을 대조하지 않습니다.
- `signals`는 자체 창의 장치 변경·절전 복귀 메시지만 모의합니다. `design`은 1366×768, 1920×1080에서 작업 표시줄 40px을 뺀 작업 영역, 6개 배율과 3개 테마를 창 안에서 모의합니다. 실물 디스플레이 검증과 구분합니다.
- 10만 개 빈 파일 분석은 `scale-probe`로 256개 확인 후 `scale`로 실행합니다. 전용 시험기 옆에 생성한 고유 하위 폴더에서만 동작합니다. C 로컬 NTFS와 1 GiB 메타데이터 예산을 확인합니다. 생성 시 볼륨·ID·크기·시각·링크 수를 메모리에 보관하고 회수 직전에 동일 개체인지 확인합니다. 중단으로 소유권 증거가 없어진 파일을 일괄 제거하지 마세요.
- 위 반복문에서 별도로 `cycles`는 VM 조회를 제외한 100회 순환, `soak`은 같은 프로세스에서 30분 관찰 두 번, `large`는 자체 생성 빈 파일 1만 개입니다. 실제 측정 중 다른 빌드나 부하 실험을 겹치지 마세요.
- `cargo test --locked --offline --features authorized-t01 --target-dir target\source-check -- --test-threads=2`는 모의 어댑터와 승인 거부 회귀 전용입니다. 실제 변경용 실행 파일을 만들지 않습니다. 두 기능을 한 번에 켜지 않습니다.

- `storage-edge`는 자체 시험 폴더의 새 파일 1 MiB만 NTFS 압축하고 GetCompressedFileSize와 대조합니다. 분석 중 범위를 바꿔 일부 집계와 비교 거부를 검사합니다. 압축 전후의 유효 크기가 같다면 실험 입력을 확인하세요.
- `hour`는 한 번의 60분 관찰입니다. 10분마다 페이지 전환·최소화·복원·끊김 표시를 반복합니다. 실제 유효 시간, 공백, 카운터 불완전 수를 각각 확인하세요.
- `study`는 입력 검증과 표시 직후 공백 회귀입니다. `durability`는 별도 10분 시험입니다. 검증기가 직접 만든 16 MiB 파일과 메모리만 사용합니다. 첫 호출을 제외하고 완료 시간과 100회 메시지 왕복을 시점별로 기록합니다.
- `cargo test --offline --locked --release --bin HackNyangBoost -- b21_profile --ignored --nocapture`로 구성 요소별 16회 비용을 봅니다. 새 열거를 지원하지 않을 때에는 기존 방식끼리 비교하므로 basic count를 확인하세요.

## 성능과 격리 시험

AC 전원, C 여유 10 GiB 이상, 추가 일감 예상량 3배 이상, 가용 RAM 3 GiB 이상, 커밋 85% 이하, CPU 75% 이하를 먼저 확인합니다. 실제 작업이 바쁘면 합성 부하는 중지합니다. 한 번에 한 시험만 실행합니다. 기존 작업본과 배포 폴더를 시험 대상으로 넣지 마세요.

- `evidence\desk.exe evidence\workload.exe M0`로 대조합니다. M4는 10회 연산, M4long은 60회 연산이며 동시 시작과 15ms 간격을 교차합니다. 1·3·5·6개 실행 단위의 동시 계산은 2개로 제한합니다.
- 창 검증기의 M1에는 기준판, Mdev1에는 보존한 dev.1, M2와 M3에는 개발판 EXE를 지정합니다. M3은 1천 개 합성 파일의 분석 도중 정밀 측정을 시작합니다. `paired`는 대조와 개발판 측정을 A/B/A′, B/A/B′ 순으로 교차합니다. `node scripts/results.js`로 각 세트 한 벌의 건수, 결과 해시와 응답을 확인합니다. 중복 데이터는 같은 검증에 섞지 않습니다.
- `rustc -O --edition 2024 scripts/slices.rs -o evidence/slices.exe` 후 `evidence\slices.exe`로 M5를 실행합니다. 각 조건에서 같은 64개 블록과 64개 짧은 요청을 처리합니다. 블록 전체가 끝날 때 응답하거나 첫 부분이 끝나면 응답하는 두 조건을 5회 교차합니다. 결과 두 값과 이벤트 수가 같아야 합니다.
- `evidence\CompilePair.exe`는 두 라이브러리와 검증 프로그램만 포함한 임시 Rust 작업공간을 새로 만들고 오프라인에서 독립 빌드합니다. x64 Job Object에 빌드 트리 커밋 256 MiB 상한을 적용합니다.
- `evidence\Quarantine.exe`는 경로 인수를 받지 않습니다. `--refusal-test`는 메타데이터를 변경하지 않고 여유 0·승인 재사용·세대 변경 거부를 검증합니다. 별도 모드 `--crash-test`는 자체 생성한 자식을 보류 직후 종료하고 감독 프로세스가 개체와 해시를 다시 확인한 뒤 복원합니다. 시험 도구가 같은 볼륨에 직접 만든 고정 크기 파일에 한해 이동·복구와 별도 제거를 검증합니다. 실패 증거는 자동으로 정리하지 않습니다.

## 빌드와 파일 처리 교차 시험

`personal`은 한 프로세스에서 1분을 네 번 재고, 세 번의 중복 등록 차단과 네 번째 비교, 세 회차 화면 전환 및 등록 해제를 확인합니다. 환경이 달라져 비교할 수 없으면 유효한 네 회차를 얻지 못한 것으로 기록합니다. `scan-pair`에는 검증 당시 dev.2 실행 파일을 `target\dev2\HackNyangBoost.exe`에 보존해야 합니다. SHA-256이 일치할 때만 실행합니다. 두 버전 모두 같은 4,096개와 논리 0.50 MiB를 확인해야 합니다.

빌드 연구에는 원격 개발 브랜치에서 받은 독립 작업본 `evidence\verified02`의 깨끗한 dev.2 소스가 필요합니다. 아래 코드는 기존 작업본을 변경하지 않습니다. 관리자 권한과 네트워크 없이 실행하며 각 모드 전에 위 자원 조건을 다시 확인합니다. 컴파일러와 잠금 의존성을 미리 준비하세요.

```powershell
$rev = git -C evidence/verified02 rev-parse HEAD
if ($LASTEXITCODE -or $rev -ne 'dd1f6159c35306ce2006ba6ce8f7ee166ba565eb') { throw 'dev.2' }
$dirty = git -C evidence/verified02 status --porcelain
if ($LASTEXITCODE -or $dirty) { throw 'source' }
& $csc /nologo /codepage:65001 /platform:x64 /r:System.Drawing.dll /r:System.Windows.Forms.dll /main:Research /out:evidence\research.exe scripts\Research.cs scripts\CompilePair.cs
if ($LASTEXITCODE) { throw 'compile' }
$mode = 'build'
.\evidence\desk.exe evidence\research.exe $mode
if ($LASTEXITCODE) { throw $mode }
$run = Get-ChildItem evidence -Directory -Filter "research-$mode-*" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
node scripts/research.js $run.FullName
if ($LASTEXITCODE) { throw 'incomplete' }
```

- `build`는 그룹 집계와 진단 소스로 구성한 작은 작업공간의 Cargo jobs 2 대 1입니다. 매번 빈 target에 빌드하며 성공과 실행 검증을 모두 요구합니다.
- `workers`는 1 대 2개, `start`는 동시 대 요청 순번 × 15ms부터 허용, `io`는 4 대 64 KiB, `slice`는 3 MiB 전체 대 첫 64 KiB 뒤 짧은 조회입니다. 나머지는 2개 작업자, 동시 시작, 64 KiB, 전체 처리 후 조회입니다. 각 요청마다 12회씩 여섯 요청을 처리합니다. 미리 생성한 파일과 캐시가 있는 조건입니다.
- 각 비교는 준비 3회와 본시험 5묶음으로 진행합니다. A/B/A′와 B/A/B′를 번갈아 사용합니다. `node scripts/research.js evidence/run-scan-pair`로 저장소 결과도 분석할 수 있습니다. 출력은 중앙값 또는 전체 이벤트 p95, 표본 수, 회차별 최소·최대, B가 낮은 묶음 수 순입니다. CPU와 시간은 ms, 메모리는 MiB, 논리 I/O는 바이트입니다. 총 시간·자원·응답을 함께 확인하고 원자료를 공유하지 마세요.

## dev.4 검증 추가

기존 Desk와 CheckWindow를 이 작업본에서 다시 컴파일하세요. 모든 시험은 신뢰하는 전체 이력이 있는 C 작업본과 전용 시험 디렉터리에서 하나씩 실행합니다. 비입력 데스크톱은 화면과 조작 대상을 분리합니다. OS 전역 설정, 계정, 파일과 네트워크는 공유하므로 시스템 변경용 격리 환경으로 사용하지 마세요.

- `exercise`는 Windows 열 장, 원래 기록 보호와 값 대조, 자체 창 두 옵션 적용·재조회·원복, VM 가정, 잘못된 경로·거부·변경·취소 뒤 전용 작은 Rust 프로젝트를 새로 만들고 승인해 결과를 실행합니다. `admission`은 소스를 한 번 더 바꾸고 조건부 실행 시 44, 안전 취소 시 이전 결과 43을 확인합니다. 실제 시작 여부는 run.txt에서 확인합니다.
- `scan3`에는 dev.3 보존본 `target\dev3\HackNyangBoost.exe`와 일치하는 SHA-256이 필요합니다. `eco`는 같은 신판에서 일반 검사와 작업자 전용 EcoQoS를 비교합니다. 실행 파일에서 정책 재조회가 불가능하면 요청 효과를 확정하지 마세요. 집계기는 `node scripts/research.js evidence/run-scan3 evidence/run-eco`입니다.
- `wake`는 완료 알림이 없던 6b925ca 실행 파일을 `target\dev4a\HackNyangBoost.exe`에 보존한 경우만 사용합니다. 체크섬은 CheckWindow에서 확인합니다. run.txt의 worker 행과 scan.csv의 같은 회차·순서 행을 대응합니다. 결과 표시가 빨라져도 작업자 처리 자체나 메시지 p95 개선을 전제하지 마세요.
- 프로필 및 사고 복구 시험은 기존 별도 절차를 유지합니다. 실제 사용자 폴더에서는 정리 시험을 하지 마세요.

### M6 전체 프로젝트 증분 빌드

재현용 신규 작업본에서 위 자원 조건을 재확인하고 별도 PowerShell 세션을 사용합니다. 준비 도구는 새 `evidence\increment04`에 로컬 복제한 dev.3에서만 동작하며 폴더가 있으면 중단합니다. 준비 빌드까지 포함하므로 C에 충분한 공간과 미리 준비한 Rust 의존성이 필요합니다. UI나 보안 설정은 변경하지 않습니다. 데스크톱 도우미와 $csc는 앞 절에서 준비합니다.

```powershell
.\scripts\PrepareIncrement.ps1
if (!$? -or (git -C evidence/increment04 rev-parse HEAD) -ne '83d017e0adda7ac3720ea0a3f1f502b7efca7318' -or (git -C evidence/increment04 status --porcelain) -ne ' M src/main.rs') { throw 'fixture' }
& $csc /nologo /codepage:65001 /platform:x64 /r:System.Drawing.dll /r:System.Windows.Forms.dll /main:Increment /out:evidence\increment.exe scripts\Increment.cs scripts\Research.cs scripts\CompilePair.cs
if ($LASTEXITCODE) { throw 'compile' }
.\evidence\desk.exe evidence\increment.exe pilot
if ($LASTEXITCODE) { throw 'pilot' }
# 실사용 CPU, 가용 RAM, 커밋과 C 여유를 다시 확인한 뒤 실행합니다.
.\evidence\desk.exe evidence\increment.exe run
if ($LASTEXITCODE) { throw 'run' }
$run = Get-ChildItem evidence -Directory -Filter "increment-*" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
node scripts/increment.js $run.FullName
if ($LASTEXITCODE) { throw 'validation' }
```

각 회에 BOOST_REV를 바꿔 패키지를 다시 컴파일합니다. 실행 결과가 새 값과 일치하는지 검사하고 기존 차분·구간 계산을 검증합니다. 준비 한 번을 제외하고 다섯 순환 순서가 온전해야 분석합니다. 전체 프로젝트 빌드 트리의 Job Object 한도는 512 MiB입니다. 기존 합성 자식의 256 MiB 한도는 유지합니다. 원자료에는 시점별 지연 배열이 포함됩니다. 집계기의 괄호는 같은 회차 A보다 낮은 횟수입니다. 지연은 회차별 p95를 짝지으며 표 전체 지연값은 합친 표본 p95입니다.

## dev.5 · M7 즉시 실행과 조건부 실행

C의 신뢰하는 전체 이력 작업본에서 앞 절의 Desk와 시험 디렉터리, $csc를 먼저 준비합니다. PowerShell 5.1 별도 세션에서 실행합니다. 기존 작업자는 그대로 두고 채점 중에는 비교를 시작하지 마세요. 호스트 안정 조건을 만족하는지 시험기에서도 다시 확인합니다. 외부 부하가 커지면 새 회차를 시작하지 않고 대기합니다.

```powershell
cargo build --release --locked --offline -j1
if ($LASTEXITCODE) { throw 'release' }
& $csc /nologo /codepage:65001 /platform:x64 /r:System.Drawing.dll /main:Admission /out:evidence\admit.exe scripts\CheckWindow.cs scripts\Admission.cs
if ($LASTEXITCODE) { throw 'instrument' }
node scripts/admission.test.js
if ($LASTEXITCODE) { throw 'audit tests' }
foreach ($order in 'pilot','AB','BA') {
    .\scripts\RunAdmission.ps1 -Order $order
    if (!$?) { throw $order }
}
```

1. 각 블록은 C 아래 새 GUID 폴더에 검증 기준 dev.4 커밋 `5f9db475ceff81bd6a055c3e8cdf8f10223e7b41`을 UTF-8 ZIP으로 풀고 전용 검증 진입부만 덧붙입니다. 빌드 스크립트를 포함한 이 고정 프로젝트를 신뢰할 때만 실행합니다. 다른 사람의 경로를 인수로 받지 않습니다. 이 경로를 일반 실행 방법으로 사용하지 마세요.
2. 최초 13회, 각 기준 빌드와 앱 시작 전 3회 연속으로 5초 간격의 예산 검사를 통과해야 합니다. CPU 40% 이하, 가용 6 GiB 이상, 커밋 75% 미만, 디스크 대기열 2 이하, C 여유 10 GiB 이상, 알려진 채점기 이름 미관측이 조건입니다. 일반 인터프리터로 실행된 채점은 이름만으로 판별할 수 없습니다. 시간 초과 블록을 분모에서 조용히 빼지 마세요. 시험기 오류와 실패한 빌드는 구분합니다.
3. 매회 같은 패키지를 먼저 base로 복원하고 새 프로세스에서 실행해 확인합니다. 동일 경로·의존성·기존 캐시에서 next로 바꿔 패키지 증분 빌드를 유발합니다. 두 조건 모두 Cargo jobs 1, dev 프로필 debug 0, codegen-units 1, incremental 1, 정적 CRT, 링크 /Brepro, 잠금·오프라인입니다. 이 링크 옵션은 시험 프로젝트의 자식 프로세스 범위에만 적용됩니다.
4. 전용 비입력 데스크톱의 실제 제품 창에서 양쪽 모두 20초 관찰 후 한 건을 승인합니다. 고정 간격과 승인 위상 때문에 저빈도 수집 주기와 맞물릴 수 있습니다. A는 즉시 실행이고 B는 실제 120초 기한과 연속 여유 조건을 거칩니다. 별도 검증기의 승인 클릭 직후 128개 요청을 보냅니다. 매 요청은 1 MiB 색인과 같은 큐에서 기다렸다가 4 KiB를 읽습니다. 측정은 색인 청크 시작부터 읽기 완료까지입니다. 같은 횟수의 창 메시지 왕복 지연을 따로 측정합니다. 그 뒤에도 결과를 기다리는 동안 추가 메시지를 기록하되 고정 구간 p95에는 넣지 않습니다.
5. `node scripts/admission.js evidence/m7-해당식별자 AB`로 해당 순서 블록을 재집계합니다. 예비 쌍은 pilot입니다. 본시험은 AB·BA 각 6쌍, 쌍마다 선행 조건 교대입니다. 순서·표본 수·시간 합계·색인 검산·실행 전후 결과 바이트·바이너리 해시를 대조합니다. 성공한 쌍의 원본 EXE 일치 수는 rawIdentical입니다. 고정 구간은 모든 승인 건을 합친 최근접 순위 p95이고 쌍별 방향은 각 실행의 p95로 계산합니다. 만료·취소·차단·실패 비율의 분모는 각 조건의 승인 건수입니다. 미실행은 완료 시간 0으로 채우지 않습니다.
6. raw 로그·프로젝트 복제본·검증 결과물은 evidence 아래에만 보관합니다. 직전 프로세스가 활동 중인 폴더를 재사용하지 않습니다. 자세한 수치와 판정은 [M7 검증 기록](ADMISSION.md)에 있습니다.
