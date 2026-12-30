---
title: Runtimes
prev: false
next: false
---

# Runtimes

Multara does not ship its own agent. Chat, code changes, and commands all go to a CLI already installed on this machine.

A runtime is that CLI: Claude Code, Codex, Cursor, and the rest. Multara finds them, caps how many can run at once, and sends the work over.

Cursor talks to the model service over HTTP/2 by default. If a turn fails with a Cursor connection interruption, choose HTTP/2 or HTTP/1.1 from the dropdown next to Continue last task. The next turn starts Cursor again.

![Runtime list](/shots/en/runtimes.png)
