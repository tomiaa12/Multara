---
name: multara-projects-and-workspaces
description: プロジェクト（要件）の作成・更新とワークスペースの紐づけを行います。複数のタスクが 1 つの成果を共有するとき、またはコードを変更する必要があるときに使います。
---

# プロジェクトとワークスペース

プロジェクトは、関連するタスクのまとまりを、同じゴールとリポジトリのコンテキストに結び付けます。プロジェクトに紐づいていないチャットでは、無関係なディレクトリを編集しないでください。

## 作成

`multara project create --name "…" [--description "…"]`

プロジェクトにフォルダーを 1 つ追加します。`--path` はリポジトリまたは通常のディレクトリを 1 つだけ渡します。複数のリポジトリを含む親ディレクトリは拒否され、個別に追加できるパスが列挙されます。

- 新しい Worktree：`multara workspace add --project PROJECT_ID --path /絶対パス --mode worktree-new --branch 新しいブランチ名 [--base 分岐元]`
- 既存ブランチを Worktree にする：`multara workspace add --project PROJECT_ID --path /絶対パス --mode worktree-existing --branch 既存ブランチ`
- 実ディレクトリを直接編集：`multara workspace add --project PROJECT_ID --path /絶対パス --mode current`

`--base` を省略すると `HEAD` から分岐します。`multara workspace list [--project PROJECT_ID]` で紐づいたディレクトリを確認します。紐づけ後は、そのプロジェクトでキューに入った実行がリポジトリのパス付きで起動します。

## 一覧 / 取得 / 更新

- `multara project list`
- `multara project get PROJECT_ID`
- `multara project update PROJECT_ID [--name "…"] [--description "…"]`

## ルール

- 複数のタスクが成果物を共有する場合は、同じプロジェクトにまとめます。
- この実行がすでにプロジェクトのワークスペースに紐づいている場合：ユーザーからコード変更を求められたら、一覧にあるディレクトリを直接編集します。
- まだプロジェクトのワークスペースがない場合：ユーザーにプロジェクトを開いてもらうか、`multara task create --project <id> --status todo` を実行します。
- 上のコマンドで Worktree か実ディレクトリかを選びます。作成後に、ディスク上の分離コピーのパスを手で書き換えないでください。
- エージェントはワークスペースのブランチを切り替え、作成、削除しません。すでにチェックアウトされているブランチだけを編集します。
- コミット済みの変更を別ブランチへ載せるときは、先に skill `multara-merging` を読んでください。既定は `multara workspace merge --into` です。対象ブランチを今のディレクトリへ pull しないでください。

## 独立した会話

ユーザーが要件の下に別の会話を作成するよう求めた場合や、既存の会話にメッセージを送る場合に使用します。現在の会話内で他のエージェントに作業を任せる場合は、引き続き `multara session delegate` を使用します。

```sh
multara session create --project PROJECT_ID --agent AGENT --title "..." --message "..."
multara session send SESSION_ID --message "..."
multara session list --project PROJECT_ID
multara session get SESSION_ID [--run RUN_ID]
multara session wait SESSION_ID --run RUN_ID --timeout 60
multara session stop SESSION_ID [--run RUN_ID]
```

- `--project` を省略すると、現在の会話に関連付けられた要件を使用します。複数の要件に関連付けるには繰り返し指定します。`--agent` と `--squad` を省略すると、現在のエージェントを使用します。
- 長いメッセージには `--message-file <path>` を使用します。`-` は標準入力です。`--attach <path>` を繰り返して添付ファイルを追加できます。`--empty` は空の会話のみを作成します。`--mode` は `auto`、`plan`、`agent` から選びます。
- 対象の会話が実行中の場合、メッセージは既定で待機します。`--if-busy reject` はエラーを返します。同じリクエストを再試行するときは、重複送信を防ぐため同じ `--request-id` を指定します。
- 結果を自動で受け取るには `--notify` を付けて、現在のターンを終了します。返された `sessionId` と `runId` で確認や待機もできます。待機がタイムアウトしても実行は停止しません。
