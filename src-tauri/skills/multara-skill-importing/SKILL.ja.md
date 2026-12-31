---
name: multara-skill-importing
description: ワークスペースの skill と組み込み skill を一覧表示します。第 1 期では URL からのインポートはサポートしません。
---

# Skill

Skill は、エージェントが読み込める操作手順です。組み込みの `multara-*` skill はアプリに同梱され、ワークスペースの skill は紐づけたリポジトリの `.cursor/skills` などのディレクトリから取得されます。

## コマンド

- `multara skill list` — 現在のワークスペースで見えるユーザー skill（スキャン結果）
- `multara skill get SKILL_ID`
- `multara skill builtin` — プロダクト組み込み skill の名前と説明
- `multara skill import` — 第 1 期では URL インポートは未実装

## ルール

- プラットフォームのオブジェクトを作成・変更する前に、対応する `multara-*` skill を読み込みます。
- SKILL.md の全文をシステムプロンプトに貼り付けないでください。ランタイムの brief には名前だけを載せ、必要になったときにファイルを読みます。
- `~/.multara/skills` はユーザー skill です。組み込みの `multara-*` と混在させないでください。

## multara skill run

CLI がある場合は SKILL.md の横に actions.json と scripts/index.mjs を用意します。照会のみ readOnly にし、必須項目と依存フォルダ名を記載します。関連プロジェクトには projectContext と project を使います。run-json と JSON 文字列を受け取り、検証して JSON オブジェクトを一つだけ出力します。更新時は SHA-256 を再計算し再承認します。インポートではフォルダ全体を保持し、未知のスクリプトを実行しません。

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
