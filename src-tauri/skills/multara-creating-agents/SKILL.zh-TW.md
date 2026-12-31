---
name: multara-creating-agents
description: 建立、更新智慧體。使用者提到 specialist、新建智慧體、修改指令或執行環境設定時使用。
---

# 智慧體

智慧體是可指派的執行者。總管 Miku 不能刪除，也不能透過 CLI 偽造 `system_key`。

## 建立

`multara agent create --name "…" --runtime-id RUNTIME_ID [--description "…"] [--instructions "…"] [--avatar "🤖"] [--skills 名稱或id,…] [--mcps 名稱或id,…]`

- `--runtime-id` 必填；一般使用 `multara runtime list` 中第一個在線的執行環境。
- 新建的是使用者 specialist，沒有 `system_key`。
- `description` 只給人看，不會進入 prompt。

## 更新

`multara agent update AGENT_ID [--name "…"] [--description "…"] [--instructions "…"] [--runtime-id RUNTIME_ID] [--avatar "…"] [--max-concurrent-tasks N] [--skills 名稱或id,…] [--mcps 名稱或id,…] [--remove-skills …] [--remove-mcps …]`

Miku 可以修改顯示名稱、工作區備註（`instructions`）、執行環境與並行數；不能修改 `system_key`，也不能刪除。

`--skills` / `--mcps` 是勾選，追加到現有清單，不會清掉原來的。取消勾選用 `--remove-skills` / `--remove-mcps`。名稱能唯一對上就用名稱；多個來源同名時，用 `multara skill list` 或 `multara mcp list` 的完整 id。使用者要求綁上 Skill 或 MCP 時直接執行，不要讓使用者自己到設定裡勾。

## 列出 / 讀取

- `multara agent list`
- `multara agent get AGENT_ID`
- `multara agent skills` — 內建 skill 名稱
- `multara skill list` — 本機掃描到的 Skill
- `multara mcp list` — 本機掃描到的 MCP

## 規則

- 建立或大幅修改智慧體：先預覽，等人確認。
- 反覆出現的能力要做成 specialist，而不是把所有工作都堆在總管身上。

## multara skill run

建立或更新前先檢查 Skill 動作。用 --skills 綁定該 Skill 與 dependencies，再用 --agent 確認 available。沒有動作就當一般 Skill 使用。請使用者在智慧體 → Skills 審查與授權，禁止自行寫入授權檔。執行時自動列出指令，查詢優先用唯讀 skill run。Miku 僅在參數明確、已授權且指令已列出時用 @action，其餘用自然語言派單。

```sh
multara skill actions example
multara skill actions example --agent AGENT_ID
multara skill run example --input '{"action":"lookup","id":"123"}'
```
