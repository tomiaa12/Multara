---
name: multara-extensions
description: Multara 사용자 확장을 만들고, 고치고, 설치한다.
---

# 확장

확장은 `~/.multara/` 아래의 디렉터리와 `multara-extension.json`입니다. 사용자 수준만 지원합니다.

- `extensions/<id>@<version>/`는 설치본이며 읽기 전용입니다.
- `extensions-dev/<name>/`는 개발 중이거나 복제본이며 쓸 수 있습니다.
- 페이지는 localStorage를 쓰지 말고 `/__multara/storage/<key>`를 사용합니다.
- 설치된 확장의 원래 지침과 SKILL.md는 바꿀 수 없습니다. 필요하면 `multara ext fork <id>`.

```bash
multara ext scaffold --id publisher.name --template view --dir <빈 디렉터리> --title 이름
multara ext dev <디렉터리>
multara ext restore-example
```

`multara.example` 이 기본으로 들어 있고, 각 확장 지점에 예시가 있으며 처음에는 꺼져 있습니다. 제거한 뒤에는 자동으로 돌아오지 않습니다. `ext restore-example` 로 꺼진 상태 그대로 되돌립니다.
