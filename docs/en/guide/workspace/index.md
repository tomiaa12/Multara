---
title: Project development
prev: false
next: false
---

# Project development

One requirement can change the frontend and the backend together. This walkthrough uses “return to the previous page after login expires”: the frontend repo gets its own branch, and the backend repo stays on the branch it already has checked out.

## Create it yourself

Write what the requirement should do, then attach the repos.

![New requirement: frontend on a Worktree, backend on the real branch](/shots/en/req-create.png)

A Git repo can be attached in two ways.

**Worktree** checks out a separate directory and puts a new branch there. The branch currently checked out in the original repo stays untouched. The frontend repo above does this, on `feat/login`.

**Real branch** edits the branch already checked out in the original repo. Commits are written back there. Choose “edit in the current directory” when you create the requirement. The backend repo above uses this.

## Let an agent create it

You can also prepare an agent whose instructions say which requirement uses which repo, and whether that repo is a Worktree or the real branch.

![The agent's instructions name the repos](/shots/en/req-agent.png)

Then @ that agent from the chat bubble at the bottom right and ask it to create the requirement.

![Create the requirement by @ the agent](/shots/en/req-bubble.png)

## Change the code in the workbench

Open the workbench after the requirement exists. The agent edits the code there, and the edits stay in the matching repo.

![The workbench editing the login page](/shots/en/workbench.png)

<video src="/shots/en/workbench.webm" controls muted loop playsinline></video>

## Merge into other branches

When the change is ready, choose “Merge into another branch” in source control. A branch without conflicts is marked fast-forward and finishes in the background. The current workspace does not have to switch over.

![A branch without conflicts finishes directly](/shots/en/req-merge.png)

A branch with conflicts waits until the end. Open that merge and hand the remaining conflicts to the agent in the current conversation.

![A merge conflict, handed to the AI](/shots/en/req-conflict.png)

## After the code is done

In the conversation, @ different agents and mark them as “Have them do it”. The lead then sends orders for what comes next: open a GitHub PR, publish the test environment, fix the linked bug, publish acceptance, and publish the ticket.

![Ask agents to finish the follow-up](/shots/en/req-handoff.png)

## Chat view

A requirement also has a chat view. Requirements stay on the left, the conversation stays in the middle, and the floating buttons on the right open changes, Git, and files.

![Chat view](/shots/en/projects-chat.png)

![Changes](/shots/en/task-changes.png)

![Diff that is not committed yet](/shots/en/task-uncommitted.png)

![Files](/shots/en/task-files.png)
