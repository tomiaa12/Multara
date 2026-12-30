---
title: 執行環境
prev: false
next: false
---

# 執行環境

Multara 沒有自己的智能體。對話、改程式、跑命令，都交給這台電腦上已經裝好的 CLI。

執行環境就是這些 CLI，例如 Claude Code、Codex、Cursor。Multara 負責發現它們、限制同時能跑幾個，再把任務派過去。

Cursor 預設用 HTTP/2 連模型服務。如果對話裡出現「和 Cursor 的連線中斷了」，可以在失敗卡片「繼續上次任務」旁邊的下拉選單裡選擇 HTTP/2 或 HTTP/1.1。下一輪會重新拉起 Cursor。

![執行環境列表](/shots/zh-TW/runtimes.png)
