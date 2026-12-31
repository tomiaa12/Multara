---
name: multara-skill-importing
description: 列出工作區 skill 與內建 skill。第一期不支援 URL 匯入。
---

# Skill

Skill 是智慧體可載入的操作說明。內建的 `multara-*` skill 由應用程式隨附提供；工作區 skill 來自綁定儲存庫中的 `.cursor/skills` 等目錄。

## 指令

- `multara skill list` — 目前工作區可見的使用者 skill（掃描結果）
- `multara skill get SKILL_ID`
- `multara skill builtin` — 產品內建 skill 的名稱與描述
- `multara skill import` — 第一期尚未實作 URL 匯入

## 規則

- 建立或修改平台物件之前，先載入對應的 `multara-*` skill。
- 不要把 SKILL.md 全文貼進系統提示詞；執行時 brief 只列出名稱，需要時再讀取檔案。
- `~/.multara/skills` 是使用者 skill，不要與內建的 `multara-*` 混用。

## multara skill run

有穩定 CLI 時，在 SKILL.md 旁提供 actions.json 和 scripts/index.mjs。僅對唯讀動作宣告 readOnly，列出必填欄位與相依目錄名。需要需求資料時設定 projectContext 並傳 project。入口接收 run-json 和 JSON 字串，檢查參數並只輸出一個 JSON 物件。更新後重算 SHA-256 並重新授權。匯入時保留整個目錄，不執行未知腳本。

```json
{
  "script": "index.mjs",
  "sha256": "<SHA-256>",
  "dependencies": [],
  "guide": "Look up one item by id",
  "actions": {"lookup": {"readOnly": true, "required": ["id"], "projectContext": false}}
}
```

`node scripts/index.mjs run-json '{"action":"lookup","id":"123"}'` → `{"ok":true,"data":{}}`

```sh
multara skill actions example
multara skill actions example --agent AGENT_ID
multara skill run example --input '{"action":"lookup","id":"123"}'
```
