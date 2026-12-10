---
name: multara-extensions
description: Multara のユーザー拡張を作成、変更、インストールする。
---

# 拡張

拡張は `~/.multara/` のディレクトリと `multara-extension.json` です。ユーザーレベルだけです。

- `extensions/<id>@<version>/` はインストール済みで読み取り専用です。
- `extensions-dev/<name>/` は開発中またはフォークで、書き込めます。
- ページは localStorage を使わず、`/__multara/storage/<key>` を使います。
- インストール済み拡張の元の指示や SKILL.md は変更できません。必要なら `multara ext fork <id>`。

```bash
multara ext scaffold --id publisher.name --template view --dir <空ディレクトリ> --title 名前
multara ext dev <ディレクトリ>
multara ext restore-example
```

`multara.example` が最初から入り、各拡張ポイントのサンプルを持ち、初期状態はオフです。削除したあとは自動では戻りません。`ext restore-example` でオフのまま戻します。
