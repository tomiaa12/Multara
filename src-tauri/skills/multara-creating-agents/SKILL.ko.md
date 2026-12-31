---
name: multara-creating-agents
description: 에이전트를 생성하고 수정합니다. 사용자가 specialist, 새 에이전트 생성, 지침 또는 런타임 설정 변경을 언급할 때 사용합니다.
---

# 에이전트

에이전트는 배정할 수 있는 실행 주체입니다. 스튜어드 에이전트 Miku는 삭제할 수 없으며, CLI로 `system_key`를 위조할 수도 없습니다.

## 생성

`multara agent create --name "…" --runtime-id RUNTIME_ID [--description "…"] [--instructions "…"] [--avatar "🤖"] [--skills 이름-또는-id,…] [--mcps 이름-또는-id,…]`

- `--runtime-id`는 필수입니다. 보통 `multara runtime list`에서 온라인인 첫 번째 런타임을 사용합니다.
- 새로 만들어지는 것은 사용자 specialist이며 `system_key`가 없습니다.
- `description`은 사람이 보기 위한 것이며 prompt에는 들어가지 않습니다.

## 수정

`multara agent update AGENT_ID [--name "…"] [--description "…"] [--instructions "…"] [--runtime-id RUNTIME_ID] [--avatar "…"] [--max-concurrent-tasks N] [--skills 이름-또는-id,…] [--mcps 이름-또는-id,…] [--remove-skills …] [--remove-mcps …]`

Miku는 표시 이름, 작업 영역 메모(`instructions`), 런타임, 동시 실행 수를 바꿀 수 있습니다. `system_key`는 바꿀 수 없고 삭제할 수도 없습니다.

`--skills`와 `--mcps`는 해당 에이전트에 체크하고 기존 목록에 추가합니다. 체크를 해제할 때는 `--remove-skills`와 `--remove-mcps`를 씁니다. 이름이 하나뿐이면 이름을 쓰고, 같은 이름이 여러 개면 `multara skill list` 또는 `multara mcp list`의 전체 id를 씁니다. 사용자가 Skill이나 MCP를 연결하라고 하면 명령을 실행하고, 설정에서 직접 체크하라고 안내하지 않습니다.

## 목록 / 조회

- `multara agent list`
- `multara agent get AGENT_ID`
- `multara agent skills` — 내장 skill 이름
- `multara skill list` — 이 컴퓨터에서 찾은 Skill
- `multara mcp list` — 이 컴퓨터에서 찾은 MCP

## 규칙

- 에이전트를 만들거나 크게 바꾸기 전에는 미리보기를 보여 주고 사람의 확인을 기다립니다.
- 반복해서 필요한 능력은 specialist로 만들고, 모든 일을 스튜어드 에이전트에게 몰아주지 마세요.

## multara skill run

생성 또는 수정 전에 작업을 확인하고 --skills 로 Skill과 dependencies를 연결하세요. --agent 로 available을 확인하세요. 일반 Skill은 그대로 사용하세요. 새 스크립트나 변경된 스크립트는 에이전트 → Skills에서 사용자가 검토하고 승인해야 합니다. 직접 승인 파일을 작성하지 마세요. 조회에는 제공된 읽기 전용 skill run을 우선 사용하세요. Miku는 승인되고 인수가 명확할 때만 표시된 @action을 사용하고 그 외에는 자연어로 위임하세요.

```sh
multara skill actions example
multara skill actions example --agent AGENT_ID
multara skill run example --input '{"action":"lookup","id":"123"}'
```
