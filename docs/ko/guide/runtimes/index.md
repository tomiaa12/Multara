---
title: 런타임
prev: false
next: false
---

# 런타임

Multara에는 자체 에이전트가 없습니다. 대화, 코드 수정, 명령은 이 컴퓨터에 설치된 CLI에 맡깁니다.

런타임은 그 CLI입니다. Claude Code, Codex, Cursor 같은 것들입니다. Multara는 이것을 찾고, 동시에 몇 개까지 돌릴지 제한한 다음, 일을 넘깁니다.

Cursor는 기본적으로 HTTP/2로 모델 서비스에 연결합니다. 대화에 Cursor 연결이 끊겼다는 실패가 나오면, 실패 카드의 드롭다운에서 HTTP/2 또는 HTTP/1.1을 선택할 수 있습니다. 다음 차례에 Cursor를 다시 시작합니다.

![런타임 목록](/shots/ko/runtimes.png)
