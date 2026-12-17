---
name: multara-merging
description: 현재 브랜치의 커밋된 변경을 다른 브랜치로 병합합니다. 어떤 브랜치로 합치기, 병합, 배포하라고 하면 먼저 이 파일을 읽으세요. 기본은 multara workspace merge --into 입니다. 원격 브랜치를 현재 디렉터리로 pull 하지 마세요.
---

# 브랜치 병합

현재 브랜치의 커밋을 다른 브랜치에 올릴 때는 Multara 병합 명령을 사용합니다. 환경 변수 `MULTARA_CLI`의 절대 경로로 호출하고, 현재 채팅 안에서만 실행합니다 (`MULTARA_SESSION_ID`가 필요합니다).

## 기본 방향

「sit에 합쳐」「main에 병합」「어떤 브랜치로 배포」라고 하거나 대상 브랜치 이름만 말하면, 현재 브랜치를 그 브랜치로 병합합니다. 현재 체크아웃은 바꾸지 않습니다.

`multara workspace merge --into <branch> [--workspace <workspace id>] [--push] [--skip-verify]`

- 작업 영역마다 한 번씩 실행합니다. 같은 소스에서 여러 브랜치로 이어서 `--into` 할 수 있습니다.
- `--push`를 붙일 때만 원격으로 푸시합니다. 배포나 푸시도 요청했을 때만 붙이세요.
- `--skip-verify`는 pre-push 훅을 건너뜁니다. 훅이 환경 문제로 실패했거나, 사용자가 건너뛰라고 할 때만 사용합니다.
- 브랜치를 전환하거나 만들거나 삭제하지 마세요. `git checkout` / `git switch`도 실행하지 마세요.
- `git fetch` 다음에 현재 디렉터리에서 `git merge`나 `git pull`을 하지 마세요. `git update-ref`나 reset으로 대상 브랜치를 고치지 마세요.
- 병합하기 전에 이전 작업 영역으로 돌아갑니다. 그 git에 커밋되지 않은 변경이나 아직 푸시하지 않은 커밋이 있으면 `workspace merge`와 `workspace merge-leave`는 이유를 남기고 실패합니다. 먼저 커밋하고 푸시한 뒤 계속하세요. 원격이 없는 저장소는 푸시가 필요 없습니다.

stdout은 JSON입니다. `status`가 `merged` 또는 `up_to_date`이면 거기서 멈추세요.

- `pushed: false`: 이번에는 원격으로 푸시하지 않았습니다. 배포하려면 같은 명령에 `--push`를 붙여 다시 실행하세요.
- `localUpdated: false`이고 `notes`가 다른 디렉터리에서 pull 하라고 하면, 그 경로는 대상 브랜치 자신의 체크아웃이지 현재 작업 영역이 아닙니다. 현재 디렉터리로 대상 브랜치를 병합하지 마세요.
- `status: conflict`: 충돌은 임시 디렉터리에서만 해결합니다. 소스 제어가 그 디렉터리를 보여 줍니다. 충돌 파일만 고치고, 그곳에서 다시 `git merge`, `pull`, `checkout`, `switch`를 실행하지 마세요. 병합 커밋을 원격으로 푸시한 뒤 `multara workspace merge-leave`로 원래 작업 공간으로 돌아갑니다. 원격이 없는 저장소는 커밋만 깨끗하면 됩니다. 충돌마다 임시 디렉터리가 생깁니다.
- 푸시가 거부되면(대상에 새 커밋이 있어 fast-forward가 아님) 결과를 사용자에게 알리고 멈추세요.

## 반대 방향은 명시했을 때만

사용자가 원격, 상대, 또는 대상 브랜치를 현재 브랜치로 합치라고 분명히 말한 때만(예: 「origin/sit을 현재 브랜치로 병합」「원격을 내려받아 여기에 합쳐」) 현재 디렉터리에서 `git merge <branch>`를 실행합니다.

그렇게 말하지 않았다면, 현재 브랜치가 뒤처졌거나, 히스토리가 갈라졌거나, `pushed`가 false이거나, notes가 다른 곳에서 pull 하라고 하거나, 푸시가 거부되어도, 대상 브랜치를 현재 체크아웃으로 병합하지 마세요.
