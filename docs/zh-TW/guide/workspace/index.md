---
title: 需求開發
prev: false
next: false
---

# 需求開發

一條需求可以同時改前端和後端。下面用「登入過期後回到原來的頁面」走一遍：前端倉庫單獨開分支，後端倉庫就在當前分支上改。

## 手動建立

新建需求時寫清楚要做什麼，再把倉庫掛上去。

![新建需求，前端用 Worktree，後端用真實分支](/shots/zh-TW/req-create.png)

Git 倉庫有兩種掛法。

**Worktree** 會另檢出一份目錄，並在上面開新分支。原倉庫當前正在用的分支不會被改到。上面的前端倉庫就是這樣，新分支是 `feat/login`。

**真實分支** 就是在原倉庫當前檢出的分支上直接改，提交寫回原倉庫。建立時選「在當前目錄修改」。上面的後端倉庫用的是這條。

## 讓智能體來建立

也可以先做一個智能體，在指令裡寫明什麼需求對應哪個倉庫、用 Worktree 還是真實分支。

![智能體指令裡寫著倉庫怎麼掛](/shots/zh-TW/req-agent.png)

然後在右下角聊天裡 @ 它，讓它建立這條需求。

![在氣泡裡 @ 智能體建立需求](/shots/zh-TW/req-bubble.png)

## 在工作台改程式

需求建好後打開工作台。智能體在這裡改程式，改動留在對應倉庫裡。

![工作台裡改登入頁](/shots/zh-TW/workbench.png)

<video src="/shots/zh-TW/workbench.webm" controls muted loop playsinline></video>

## 合併到其他分支

改完可以從原始碼管理裡選擇「合併到其他分支」。沒有衝突的分支標成可快進，會在背景直接完成，當前工作區不用切過去。

![沒有衝突的分支會直接完成](/shots/zh-TW/req-merge.png)

有衝突的分支會留到最後。打開那次合併，把剩下的衝突交給當前會話的智能體。

![合併遇到衝突，交給 AI 解決](/shots/zh-TW/req-conflict.png)

## 做完之後

開發完了，在對話裡 @ 不同的智能體並標成「讓他做」。負責人會派單，把後面的事分出去：發起 GitHub PR、發布測試環境、按 bug 單連結去修、發布驗收、發布工單。

![在對話裡 @ 智能體做後續](/shots/zh-TW/req-handoff.png)

## 對話模式

需求還有一種視圖是對話。左邊是需求列表，中間是這次對話，右邊一排懸浮按鈕可以打開變更、Git 和檔案。

![對話模式](/shots/zh-TW/projects-chat.png)

![變更](/shots/zh-TW/task-changes.png)

![還沒提交的 diff](/shots/zh-TW/task-uncommitted.png)

![檔案](/shots/zh-TW/task-files.png)
