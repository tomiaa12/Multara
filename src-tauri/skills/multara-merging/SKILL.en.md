---
name: multara-merging
description: Merge committed work from the current branch into another branch. Read this before landing, merging, or publishing onto a named branch. Default to multara workspace merge --into. Do not pull the remote branch into the current directory.
---

# Branch merge

To land commits from the current branch onto another branch, use Multara's merge command. Invoke the absolute path in `MULTARA_CLI`. It only works inside the current chat (it needs `MULTARA_SESSION_ID`).

## Default direction

When the user says "merge into sit", "land on main", "publish to a branch", or only names the target branch, merge the current branch into that branch. The current checkout stays:

`multara workspace merge --into <branch> [--workspace <workspace id>] [--push] [--skip-verify]`

- Run it once per workspace. The same source can `--into` several branches.
- `--push` is what publishes the result to the remote. Add it only when the user also asks to publish or push.
- `--skip-verify` skips pre-push hooks. Use it only when a hook fails because of the environment, or when the user asks to skip hooks.
- Do not switch, create, or delete branches. Do not run `git checkout` or `git switch`.
- Do not `git fetch` and then `git merge` or `git pull` in the current directory. Do not `git update-ref` or reset the target branch.
- Merging first returns to the previous workspace. If that git still has uncommitted changes, or commits that are not pushed, `workspace merge` and `workspace merge-leave` fail and say why. Commit and push, then continue. A repository with no remote does not need a push.

stdout is JSON. Stop when `status` is `merged` or `up_to_date`.

- `pushed: false`: this run did not push. To publish, run the same command again with `--push`.
- `localUpdated: false` and `notes` tell you to pull in another directory: that path is the target branch's own checkout, not the current workspace. Do not merge the target into the current directory.
- `status: conflict`: resolve conflicts only in the temporary directory. Source control lists it. Edit conflict files there; do not run `git merge`, `pull`, `checkout`, or `switch` again. After the merge commit is pushed, run `multara workspace merge-leave` to return to the original workspace. A repository with no remote only needs a clean commit. Each conflict has its own temporary directory.
- Push rejected (the target has new commits, not a fast-forward): tell the user the result, then stop.

## The only reverse direction

Run `git merge <branch>` in the current directory only when the user explicitly says to merge the remote, the other branch, or the target into the current branch (for example "merge origin/sit into the current branch" or "pull the remote down and merge it here").

If they did not say that, do not merge the target into the current checkout — even when the current branch is behind, the histories diverge, `pushed` is false, notes say to pull somewhere else, or the push is rejected.
