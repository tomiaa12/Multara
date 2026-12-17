---
name: multara-merging
description: 把当前分支已提交的改动合并到其他分支。用户说合到、合并到、发布到某个分支时先读这个文件。默认用 multara workspace merge --into，不要把远端分支拉进当前目录。
---

# 分支合并

把当前已提交的改动合到别的分支时，用 Multara 的合并命令。用环境变量 `MULTARA_CLI` 的绝对路径调用，而且只能在当前聊天里执行（命令依赖 `MULTARA_SESSION_ID`）。

## 默认方向

用户说「合到 sit」「合并到 main」「发布到某个分支」，或只点名目标分支时，都是把当前分支合并进那个分支，不改当前检出：

`multara workspace merge --into <分支> [--workspace <工作区 id>] [--push] [--skip-verify]`

- 多个工作区各执行一次。同一个来源可以连续 `--into` 多个分支。
- `--push` 才会把结果推到远程。用户同时要求发布、推送、推到远端时才加。
- `--skip-verify` 跳过 pre-push 钩子。只在钩子因环境失败、或用户要求跳过时使用。
- 不要切换、新建、删除分支，不要 `git checkout` / `git switch`。
- 不要 `git fetch` 之后在当前目录执行 `git merge`、`git pull`，也不要 `git update-ref` 或 reset 去改目标分支。
- 合并前会先回到原来的工作区。这个 git 还有未提交的改动，或提交还没推到远程时，`workspace merge` 和 `workspace merge-leave` 都会直接失败并写出原因。先提交并推送，再继续。仓库没有远程时不要求推送。

stdout 是 JSON。`status` 为 `merged` 或 `up_to_date` 就停在这一步。

- `pushed: false`：这次没有推远程。要发布就同一条命令加上 `--push` 再执行一次。
- `localUpdated: false`，`notes` 让你到另一个目录拉取：那个路径是目标分支自己的检出，不是当前工作区。不要在当前目录把目标分支合进来。
- `status: conflict`：冲突在临时目录里解决。源码管理会列出这个目录。只改冲突文件，不要在那里再执行 `git merge`、`pull`、`checkout`、`switch`。提交并推送到远程后执行 `multara workspace merge-leave`，回到原来的工作区。仓库没有远程时，提交干净即可。每个冲突各有一个临时目录。
- 推送被拒绝（目标分支有新提交、非快进）：把结果告诉用户，然后停下来。

## 唯一的反方向

只有用户明确说把远端、对方或目标分支合进当前分支（例如「把 origin/sit 合到当前分支」「把远端拉下来再合」）时，才在当前目录执行 `git merge <分支>`。

用户没这么说时，即使当前分支落后于目标、历史分叉、`pushed` 为 false、notes 要求到别处拉取、或推送被拒绝，也不要把目标分支合并进当前检出。
