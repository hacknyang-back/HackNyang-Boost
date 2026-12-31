# 개발자용 빌드와 시험

Windows 11 x64에서 Rust stable MSVC, Visual Studio 2022 C++ Build Tools, Windows SDK가 필요합니다. 배포 ZIP 사용자는 이 도구가 필요 없습니다.

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
```

기본 결과는 `target\release\HackNyangBoost.exe`입니다. 저장소 설정은 MSVC 런타임을 정적으로 연결합니다. 로컬에 의존성이 준비되면 각 Cargo 명령에서 지원하는 경우 `--offline`을 추가할 수 있습니다.

기본판은 설정 쓰기가 잠겨 있습니다. 격리 시험은 별도 폴더를 쓰세요. 아래 구성은 시험 파일을 만들고 실제 전원 설정에는 쓰지 않습니다.

```powershell
cargo test --locked --features isolated
cargo build --locked --release --features isolated --target-dir target\practice
```

## 실제 창 검증

Windows PowerShell 5.1에서 위 빌드가 끝난 뒤 실행합니다. 기존 부스트냥 창을 사용하지 않고 검증기가 새로 연 창만 시험합니다. 시험용 EXE 옆에 저장 파일이 생길 수 있습니다. 생성한 원본과 화면 캡처는 커밋하지 마세요.

```powershell
New-Item -ItemType Directory -Force .\evidence | Out-Null
& "$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe" /nologo /codepage:65001 /out:evidence\check.exe /platform:x64 /r:System.Drawing.dll scripts\CheckWindow.cs
$exe = ".\target\release\HackNyangBoost.exe"
.\evidence\check.exe evidence\lock $exe locked
.\evidence\check.exe evidence\keyboard $exe keys
.\evidence\check.exe evidence\background $exe minimized
.\evidence\check.exe evidence\host $exe host
.\evidence\check.exe evidence\earlyback $exe earlyback
.\evidence\check.exe evidence\signals $exe signals
.\evidence\check.exe evidence\design $exe design
.\evidence\check.exe evidence\marked $exe marks
.\evidence\check.exe evidence\plain $exe none
.\evidence\check.exe evidence\practice .\target\practice\release\HackNyangBoost.exe isolated
rustc --edition 2024 scripts\compare.rs -o evidence\compare.exe
.\evidence\compare.exe evidence\marked
```

signals는 시험 창에만 모의 전원·장치 알림을 보냅니다. design은 창 안에서만 밝기, 고대비, 작업 영역과 배율을 바꿔 화면에 들어가는지 확인합니다. 실제 Windows 설정을 바꾸지 않습니다. 각 시험은 한 번에 하나씩 실행하세요.

위 실측 검증기는 해당 Windows 환경에서 영문 성능 카운터를 사용할 수 있어야 합니다. 네트워크 대조는 인터페이스를 하나만 식별할 때 수행합니다. 실측과 모의 시험을 구분하고 승인되지 않은 실제 설정 변경은 하지 마세요.
