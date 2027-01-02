# 부스트냥 v0.2.0-preview.1

Windows 11 x64용 휴대용 공개 시험판입니다. ZIP과 SHA256SUMS.txt를 받아 SHA-256을 대조한 뒤 기존 설치 폴더와 다른 빈 폴더에 풀어 주세요. 일반 권한으로 HackNyangBoost.exe를 실행해 ‘1분 측정 시작’을 누르세요. 독립 EXE도 제공합니다. 디지털 서명은 없습니다.

이전 공개판에서 Windows 점검, VMware 호스트 여유 추정, 작업 중 관찰, 선택 폴더의 저장 공간 분석, 독립 Rust 빌드의 개별 승인을 추가했습니다. 강제 RAM 정리, 사용자 자료 삭제, 기존 앱·VM 및 전역 설정 변경은 잠겨 있습니다.

dev.5의 동일 작업 12쌍에서 즉시 실행과 조건부 실행의 대기 포함 중앙값은 5.835초와 13.957초, 짧은 요청 p95는 0.849ms와 0.871ms였습니다. 모든 쌍의 결과물이 일치했습니다. 자체 색인 분할 실험의 짧은 조회 p95는 6.779ms에서 0.078ms로 줄었으며 적용 범위는 직접 제어하는 큐에 한정됩니다.

dev.5 유휴·정밀 측정 전용 상주 RAM은 평균 3.77·10.37 MiB였습니다. 60분 관찰 공백 0개, 카운터 불완전 3개였습니다. 실제 다중 VM, 고부하 채점, 사람의 입력·체감, 개발 도구 없는 PC와 실물 접근성은 미검증입니다.

[사용법](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.2.0-preview.1/docs/집에서_측정하기.txt) · [변경 이력](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.2.0-preview.1/CHANGELOG.md) · [시험 결과](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.2.0-preview.1/DEV_LOG.md)

## v0.2.0-dev.5 · 개발 전용

[실제 시작 조건 비교](ADMISSION.md)와 회귀 결과만으로 정식 발행 기준을 충족하지 못했습니다. 실제 다중 VM과 사용자 체감, 개발 도구 없는 별도 기기·접근성·배포 무결성 등 미검증 항목이 남아 있습니다. 개발 브랜치에 보존하며 정식 태그, 공개 실행 파일과 업데이트는 제공하지 않습니다.

## v0.2.0-dev.4 · 개발 전용

개발 브랜치에서만 검증합니다. [사용 설명서](집에서_측정하기.txt)와 [검증 범위](../DEV_LOG.md)를 확인하세요. Windows 설정은 사용자 직접 검토이며 자동 원복은 부스트냥 창의 두 옵션에 한정합니다. 새 빌드는 신뢰된 독립 Rust 프로젝트에만 사용하세요. 빌드 스크립트는 사용자 권한으로 실행됩니다. ZIP·태그·서명·공개 발행은 없습니다.

## v0.2.0-dev.3 · 개발 전용

로컬에서 검증하는 중입니다. 서명·패키징·공개 배포를 하지 않았습니다. 아래 다운로드와 해시는 기존 공개판에만 해당합니다.

## 부스트냥 v0.1.0-preview.4

Windows 11 x64에서 1분 동안 컴퓨터가 느려진 순간을 살펴보는 시험판입니다. **설정 변경과 복구는 잠겨 있습니다. 실제 PC에 설정 변경 기능을 적용해 본 적이 없습니다.** 속도 향상을 약속하지 않습니다.

- 첫 화면에서 **1분 측정 시작**을 누르세요. 작업하다 끊기면 **방금 끊겼어요**를 누르세요.
- 넓어진 그래프에서 표시한 시각과 그 전후의 CPU 사용률을 살펴보세요. 측정이 빠진 구간은 비교에서 제외합니다.
- 상세 진단의 첫 화면은 요약입니다. 기존 목록은 **앱과 장치 전체 보기**에서 열 수 있습니다.
- 이전 공개판보다 EXE와 ZIP이 조금 커졌습니다. 같은 시험 PC에서 상세 진단 중 본체와 보조 프로그램을 합친 최대 상주 메모리는 약 55 MiB에서 44 MiB로 줄었습니다. PC와 실행 중인 작업에 따라 달라집니다.

**Assets**에서 `HackNyangBoost-0.1.0-preview.4-x64-portable.zip`과 `SHA256SUMS.txt`를 받으세요. ZIP을 새 폴더에 풀고 `HackNyangBoost.exe`를 일반 권한으로 실행하세요. 필요한 런타임이 포함돼 있습니다.

디지털 서명이 없어 Windows에서 경고할 수 있습니다. 보안 기능을 끄지 마세요. [사용법과 해시 확인 방법](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.1.0-preview.4/README.md) · [개발과 측정 기록](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.1.0-preview.4/DEV_LOG.md) · [다음 계획](https://github.com/hacknyang-back/HackNyang-Boost/blob/v0.1.0-preview.4/ROADMAP.md)
