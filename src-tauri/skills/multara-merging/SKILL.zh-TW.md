---
name: multara-merging
description: 把目前分支已提交的改動合併到其他分支。使用者說合到、合併到、發布到某個分支時先讀這個檔案。預設用 multara workspace merge --into，不要把遠端分支拉進目前目錄。
---

# 分支合併

把目前已提交的改動合到別的分支時，用 Multara 的合併命令。用環境變數 `MULTARA_CLI` 的絕對路徑呼叫，而且只能在目前聊天裡執行（命令依賴 `MULTARA_SESSION_ID`）。

## 預設方向

使用者說「合到 sit」「合併到 main」「發布到某個分支」，或只點名目標分支時，都是把目前分支合併進那個分支，不改目前檢出：

`multara workspace merge --into <分支> [--workspace <工作區 id>] [--push] [--skip-verify]`

- 多個工作區各執行一次。同一個來源可以連續 `--into` 多個分支。
- `--push` 才會把結果推到遠端。使用者同時要求發布、推送、推到遠端時才加。
- `--skip-verify` 跳過 pre-push 鉤子。只在鉤子因環境失敗、或使用者要求跳過時使用。
- 不要切換、建立、刪除分支，不要 `git checkout` / `git switch`。
- 不要 `git fetch` 之後在目前目錄執行 `git merge`、`git pull`，也不要 `git update-ref` 或 reset 去改目標分支。
- 合併前會先回到原來的工作區。這個 git 還有未提交的改動，或提交還沒推到遠端時，`workspace merge` 和 `workspace merge-leave` 都會直接失敗並寫出原因。先提交並推送，再繼續。倉庫沒有遠端時不要求推送。

stdout 是 JSON。`status` 為 `merged` 或 `up_to_date` 就停在這一步。

- `pushed: false`：這次沒有推遠端。要發布就同一條命令加上 `--push` 再執行一次。
- `localUpdated: false`，`notes` 讓你到另一個目錄拉取：那個路徑是目標分支自己的檢出，不是目前工作區。不要在目前目錄把目標分支合進來。
- `status: conflict`：衝突在臨時目錄裡解決。源碼管理會列出這個目錄。只改衝突檔案，不要在那裡再執行 `git merge`、`pull`、`checkout`、`switch`。提交並推送到遠端後執行 `multara workspace merge-leave`，回到原來的工作區。倉庫沒有遠端時，提交乾淨即可。每個衝突各有一個臨時目錄。
- 推送被拒絕（目標分支有新提交、非快進）：把結果告訴使用者，然後停下來。

## 唯一的反方向

只有使用者明確說把遠端、對方或目標分支合進目前分支（例如「把 origin/sit 合到目前分支」「把遠端拉下來再合」）時，才在目前目錄執行 `git merge <分支>`。

使用者沒這麼說時，即使目前分支落後於目標、歷史分叉、`pushed` 為 false、notes 要求到別處拉取、或推送被拒絕，也不要把目標分支合併進目前檢出。
