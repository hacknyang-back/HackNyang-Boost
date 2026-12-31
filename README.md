# 부스트냥 · HackNyang Boost

컴퓨터가 잠깐 멈춘 순간에 어떤 일이 있었을까요? 부스트냥은 Windows에서 60초 동안 컴퓨터의 바쁜 정도와 메모리, 저장장치, 네트워크를 살펴봅니다. 끊김을 표시하면 그 전후를 비슷한 작업을 하던 시간과 비교합니다.

**v0.1.0-preview.4은 Windows 11 x64용 읽기 전용 시험판입니다.** 설정 변경 기능은 잠겨 있고 실제 PC에 적용해 본 적이 없습니다. 성능 향상을 약속하지 않습니다.

![CPU와 메모리를 빠르게 확인한 시작 화면](docs/images/home.png)

## 받는 법

[시험판 다운로드 페이지](https://github.com/hacknyang-back/HackNyang-Boost/releases/tag/v0.1.0-preview.4)의 **Assets**에서 다음 두 파일을 받으세요.

- `HackNyangBoost-0.1.0-preview.4-x64-portable.zip`은 실행 파일과 사용 안내, 라이선스가 들어 있는 압축 파일입니다.
- `SHA256SUMS.txt`는 내려받은 파일이 원본과 같은지 비교할 때 씁니다.

압축 파일 안의 실행 파일에 MSVC 런타임을 포함했습니다. 소스 코드 압축본을 받거나 개발 도구를 설치할 필요가 없습니다.

## 쓰는 법 3단계

1. ZIP을 쓰기 가능한 새 폴더에 풀고 **HackNyangBoost.exe**를 일반 권한으로 여세요. 첫 화면은 CPU와 메모리를 약 1초간 확인한 결과입니다.
2. **1분 측정 시작**을 누르고 평소처럼 작업하세요. 60초 동안 끊길 때마다 **방금 끊겼어요**를 누르세요. 끊기지 않으면 누르지 않아도 됩니다.
3. 결과를 읽고 필요하면 **결과 파일 저장**을 누르세요. 실행 파일 옆에 `Boost-summary-숫자.txt` 한 개가 생깁니다. **공유용 요약**에서 내용을 미리 볼 수 있습니다.

![1분 동안 느린 순간을 표시하는 화면](docs/images/measuring.png)

### 그래프 읽는 법

결과 그래프는 창의 가로 폭을 따라 펼쳐집니다. 점이 높을수록 그때 CPU가 더 바빴다는 뜻입니다. 세로선은 버튼을 누른 순간이고 음영은 그 전후입니다. ×가 보이면 그 구간은 측정하지 못했습니다. 위 사진 속 표시는 시험 도구가 누른 것입니다.

1초보다 짧은 끊김은 놓칠 수 있습니다. 같은 시각에 바빴던 앱이 원인이라고 단정할 수 없습니다. 자료가 부족하면 설정 변경을 추천하지 않습니다.

## 어떤 정보가 남나요?

저장 파일에는 초별 사용량과 표시 시각, CPU 코어 수와 전체 메모리, VMware 버전과 실행 중인 가상 머신 수가 들어갑니다. 가상 머신 실행 방식과 Windows 보안 기능인 VBS의 상태도 함께 적습니다. 읽지 못한 값은 미확인으로 표시합니다.

사용자 이름, 컴퓨터 이름, 앱 이름, 파일 경로, 창 제목, VM 이름과 네트워크 주소는 넣지 않습니다. 파일을 자동 전송하지 않습니다. 창을 닫으면 앱 안의 측정 기록은 사라집니다.

**호스트 상세 진단**에서는 먼저 요약을 보여 줍니다. **앱과 장치 전체 보기**와 **전체 기록**에는 앱 이름이 나옵니다. 개인정보가 포함될 수 있는 화면 사진 대신 내용을 확인한 요약 파일을 공유하세요. VMware가 없어도 60초 측정을 사용할 수 있습니다. VMware를 쓰면 [집에서 여러 VM과 함께 측정하는 법](docs/집에서_측정하기.txt)을 참고하세요.

## 부스트냥이 하지 않는 일

- RAM 강제 비우기, Defender 끄기, 레지스트리 청소
- 전원 계획 바꾸기, VBS 끄기, 프로그램 종료, VM 설정 변경
- VMware 자동 업데이트, 시작 프로그램 등록, 관리자 권한 요청

## Windows 경고와 파일 확인

이 시험판에는 디지털 서명이 없습니다. 배포 이력이 적은 파일은 [Microsoft Defender SmartScreen](https://learn.microsoft.com/en-us/windows/security/operating-system-security/virus-and-threat-protection/microsoft-defender-smartscreen/)이 경고할 수 있습니다. 경고를 무시하거나 보안 기능을 끄지 마세요.

두 파일을 받은 폴더에서 PowerShell을 열고 다음 명령을 실행하세요.

```powershell
(Get-FileHash -Algorithm SHA256 -LiteralPath .\HackNyangBoost-0.1.0-preview.4-x64-portable.zip).Hash
Get-Content -LiteralPath .\SHA256SUMS.txt
```

첫 줄의 64자리 값과 두 번째 줄의 파일 이름 앞 64자리가 같아야 합니다. 다르거나 출처를 확신할 수 없다면 실행하지 마세요. [SHA-256 비교](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.utility/get-filehash?view=powershell-5.1)는 파일이 같은지 확인하는 방법입니다. 악성코드 검사나 배포자 신원 확인은 별도로 필요합니다.

## 지우는 법

창을 닫고 압축을 풀었던 전용 폴더를 지우면 됩니다. 보관할 측정 결과 파일은 먼저 다른 곳에 옮기세요.

## 더 알아보기

[개발 기록](DEV_LOG.md) · [바뀐 점](CHANGELOG.md) · [로드맵](ROADMAP.md) · [개발자용 빌드와 검증](docs/BUILD.md) · [Apache-2.0](LICENSE) · [사용한 부품](THIRD_PARTY_NOTICES.txt)
