---
title: 运行时
prev: false
next: false
---

# 运行时

Multara 没有自己的智能体。对话、改代码、跑命令，都交给本机已经装好的 CLI。

运行时就是这些 CLI，比如 Claude Code、Codex、Cursor。Multara 负责发现它们、限制同时能跑几个，再把任务派过去。

Cursor 默认用 HTTP/2 连模型服务。如果对话里出现「和 Cursor 的连接中断了」，可以在失败卡片「继续上次任务」旁边的下拉框里选择 HTTP/2 或 HTTP/1.1。下一轮会重新拉起 Cursor。

![运行时列表](/shots/zh-CN/runtimes.png)
