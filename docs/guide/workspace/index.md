---
title: 需求开发
prev: false
next: false
---

# 需求开发

一条需求可以同时改前端和后端。下面用「登录过期后回到原来的页面」走一遍：前端仓库单独开分支，后端仓库就在当前分支上改。

## 手动创建

新建需求时写清楚要做什么，再把仓库挂上去。

![新建需求，前端用 Worktree，后端用真实分支](/shots/zh-CN/req-create.png)

Git 仓库有两种挂法。

**Worktree** 会另检出一份目录，并在上面开新分支。原仓库当前正在用的分支不会被改到。上面的前端仓库就是这样，新分支是 `feat/login`。

**真实分支** 就是在原仓库当前检出的分支上直接改，提交写回原仓库。创建时选「在当前目录修改」。上面的后端仓库用的是这条。

## 让智能体来创建

也可以先做一个智能体，在指令里写明什么需求对应哪个仓库、用 Worktree 还是真实分支。

![智能体指令里写着仓库怎么挂](/shots/zh-CN/req-agent.png)

然后在右下角聊天里 @ 它，让它创建这条需求。

![在气泡里 @ 智能体创建需求](/shots/zh-CN/req-bubble.png)

## 在工作台改代码

需求建好后打开工作台。智能体在这里改代码，改动留在对应仓库里。

![工作台里改登录页](/shots/zh-CN/workbench.png)

<video src="/shots/zh-CN/workbench.webm" controls muted loop playsinline></video>

## 合并到其他分支

改完可以从源码管理里选择「合并到其他分支」。没有冲突的分支标成可快进，会在后台直接完成，当前工作区不用切过去。

![没有冲突的分支会直接完成](/shots/zh-CN/req-merge.png)

有冲突的分支会留到最后。打开那次合并，把剩下的冲突交给当前会话的智能体。

![合并遇到冲突，交给 AI 解决](/shots/zh-CN/req-conflict.png)

## 做完之后

开发完了，在对话里 @ 不同的智能体并标成「让他做」。负责人会派单，把后面的事分出去：发起 GitHub PR、发布测试环境、按 bug 单链接去修、发布验收、发布工单。

![在对话里 @ 智能体做后续](/shots/zh-CN/req-handoff.png)

## 对话模式

需求还有一种视图是对话。左边是需求列表，中间是这次对话，右边一排悬浮按钮可以打开更改、Git 和文件。

![对话模式](/shots/zh-CN/projects-chat.png)

![更改](/shots/zh-CN/task-changes.png)

![还没提交的 diff](/shots/zh-CN/task-uncommitted.png)

![文件](/shots/zh-CN/task-files.png)
