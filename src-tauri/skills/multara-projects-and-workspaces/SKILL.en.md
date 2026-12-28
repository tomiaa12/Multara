---
name: multara-projects-and-workspaces
description: Create and update projects (requirements) and bind workspaces. Use when several tasks share one outcome, or when code needs to change.
---

# Projects and workspaces

A project ties a group of related tasks to the same goal and repository context. In a chat that isn't bound to a project, don't edit arbitrary directories.

## Create

`multara project create --name "…" [--description "…"]`

Add one folder to the project. `--path` is a single repository or plain directory. A parent that contains several repositories is rejected and the paths are listed.

- New Worktree: `multara workspace add --project PROJECT_ID --path /absolute/path --mode worktree-new --branch new-name [--base source-branch]`
- Existing branch as a Worktree: `multara workspace add --project PROJECT_ID --path /absolute/path --mode worktree-existing --branch existing-name`
- Edit the real directory: `multara workspace add --project PROJECT_ID --path /absolute/path --mode current`

`--base` defaults to `HEAD`. `multara workspace list [--project PROJECT_ID]` lists bound directories. Once bound, queued runs under that project start with the repository path.

## List / get / update

- `multara project list`
- `multara project get PROJECT_ID`
- `multara project update PROJECT_ID [--name "…"] [--description "…"]`

## Rules

- When several tasks share a deliverable, put them under the same project.
- If this run is already bound to a project workspace: when the user asks for code changes, edit the listed directories directly.
- If there is no project workspace yet: ask the user to open a project, or run `multara task create --project <id> --status todo`.
- Choose a Worktree or the real directory with the command above. After it is created, don't hand-edit the isolated copy on disk.
- An agent must not switch, create, or delete a workspace branch. Edit only the branch that is already checked out.
- To land committed work on another branch, read the `multara-merging` skill first. Default to `multara workspace merge --into`. Do not pull the target branch into the current directory.

## Independent conversations

Use these commands when the user asks to start a separate conversation under a requirement or to continue an existing conversation. To hand work to another agent within the current conversation, continue to use `multara session delegate`.

```sh
multara session create --project PROJECT_ID --agent AGENT --title "..." --message "..."
multara session send SESSION_ID --message "..."
multara session list --project PROJECT_ID
multara session get SESSION_ID [--run RUN_ID]
multara session wait SESSION_ID --run RUN_ID --timeout 60
multara session stop SESSION_ID [--run RUN_ID]
```

- Without `--project`, the requirements linked to the current conversation are used. Repeat it to link multiple requirements. Without `--agent` or `--squad`, the current agent is used.
- For long messages, use `--message-file <path>`; `-` reads standard input. Repeat `--attach <path>` to add attachments. `--empty` creates an empty conversation. `--mode` accepts `auto`, `plan`, or `agent`.
- If the target conversation is running, messages are queued by default; `--if-busy reject` returns an error. When retrying the same request, pass the same `--request-id` to avoid sending duplicates.
- To receive the result automatically, add `--notify` and end the current turn. You can also query or wait using the returned `sessionId` and `runId`; a wait timeout does not stop the run.
