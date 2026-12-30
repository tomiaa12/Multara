---
title: ランタイム
prev: false
next: false
---

# ランタイム

Multara 自身のエージェントはありません。会話、コードの変更、コマンドは、このマシンに入っている CLI に渡します。

ランタイムとはその CLI です。Claude Code、Codex、Cursor などです。Multara はそれらを見つけ、同時に動ける数を抑え、仕事を渡します。

Cursor は既定で HTTP/2 を使ってモデルサービスに接続します。会話に Cursor との接続切断が出たら、失敗カードのドロップダウンで HTTP/2 か HTTP/1.1 を選べます。次のターンで Cursor を起動し直します。

![ランタイム一覧](/shots/ja/runtimes.png)
