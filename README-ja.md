<div align="center">

<img src="src-tauri/icons/icon.png" width="88" alt="Multara">

# Multara

**エージェントチームでフルスタックを届ける**

チームとエージェントが同じワークスペースを使い、担当者がタスクを振ります。

[![Release](https://img.shields.io/github/v/release/tomiaa12/Multara?style=flat&color=4f6ef7)](https://github.com/tomiaa12/Multara/releases/latest)
[![Stars](https://img.shields.io/github/stars/tomiaa12/Multara?style=flat)](https://github.com/tomiaa12/Multara/stargazers)
![Platforms](https://img.shields.io/badge/platform-Windows%20x64%20%7C%20macOS%20Apple%20Silicon-4f6ef7?style=flat)

**[English](README.md) · [简体中文](README-zh-CN.md) · [繁體中文](README-zh-TW.md) · 日本語 · [한국어](README-ko.md)**

<p>
  <a href="https://github.com/tomiaa12/Multara/releases/latest"><img alt="Multara をダウンロード" src="https://img.shields.io/badge/Download-Multara-111111?style=for-the-badge"></a>
  &nbsp;
  <a href="https://tomiaa12.github.io/Multara/"><img alt="ウェブサイト" src="https://img.shields.io/badge/Website-Multara-4f6ef7?style=for-the-badge"></a>
</p>

</div>

**macOS での初回起動**

macOS 版は署名されていません。ダウンロード元が信頼できることを確認し、`Multara.app` を「アプリケーション」フォルダに移動してください。初回起動前に「ターミナル」で次のコマンドを実行してください。

```sh
xattr -cr /Applications/Multara.app
```

<p align="center">
  <img src="docs/public/shots/ja/workbench.png" alt="Multara のワークベンチ" width="100%">
</p>

## 複数のエージェント

Cursor、Claude、Codex を同じワークスペースに置けます。実行環境、モデル、同時実行数はそれぞれ別です。

<p align="center">
  <img src="docs/public/shots/ja/agents.png" alt="アバター付きのエージェント一覧と、右のチャットでフロント担当を作成" width="100%">
</p>

## タスクと小隊

ボード上の仕事は一人にも小隊にも渡せます。小隊はまずリーダーが動き、その後に他のメンバーが続きます。

<p align="center">
  <img src="docs/public/shots/ja/tasks.png" alt="進行中、未着手、完了のカードが並ぶタスクボード" width="100%">
</p>

## 受信トレイ

バブル、タスク、ワークベンチで見終えていない会話はここに戻ります。未読数はサイドバーに残り、開いてから確認します。

<p align="center">
  <img src="docs/public/shots/ja/inbox.png" alt="チャット、タスク、連携で絞り込める未読の受信トレイ" width="100%">
</p>

## ほかのツールから移す

Cursor、Claude、Codex の Skill と MCP は、出典のあいだで移動・コピーでき、Multara にそのまま出せます。

<p align="center">
  <img src="docs/public/shots/ja/skills.png" alt="Multara、Claude Code、Cursor の Skill。移動とコピーができる" width="49%">
  &nbsp;
  <img src="docs/public/shots/ja/mcp.png" alt="Multara、Codex、Cursor の MCP。移動とコピーができる" width="49%">
</p>

## 連携

いつものチャットツールから仕事を渡し、会話と返信は Multara に残します。

Feishu · Slack · WeChat · DingTalk · WeCom · Telegram · QQ

<p align="center">
  <img src="docs/public/shots/ja/channels.png" alt="連携を追加：Feishu、Slack、DingTalk、WeCom、Telegram、WeChat、QQ" width="100%">
</p>

## 複数のマシン

相手のパソコンに繋ぐことも、相手をこのマシンに招くこともできます。繋ぎに行けば相手のプロジェクトが見え、招いた相手は役割に応じて閲覧と編集が決まります。

<p align="center">
  <img src="docs/public/shots/ja/remote.png" alt="接続中のホスト：林澄のパソコンはオンライン、スタジオのマシンはオフライン" width="100%">
</p>

## ウェブ、スマホ、iPad

同じネットワークなら、ブラウザでアドレスを開いてペアリングコードを入れれば使えます。スマホは一覧を一列にし、iPad ではボードが横に並びます。

<p align="center">
  <img src="docs/public/shots/ja/screen-phone.png" alt="iPhone の受信トレイ" width="22%">
  &nbsp;
  <img src="docs/public/shots/ja/screen-tablet.png" alt="iPad のタスクボード" width="32%">
  &nbsp;
  <img src="docs/public/shots/ja/tasks.png" alt="ブラウザのタスクボード" width="40%">
</p>

<p align="center">iPhone · iPad · ウェブ</p>

<p align="center">ローカル優先の AI コーディング作業台</p>
