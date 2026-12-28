---
name: multara-lead
description: Decide whether this run owns the session or is doing one order. The owner delegates or does the work; a member writes the result in the reply and the system hands it back. Read the role in the runtime brief first.
---

# Owner and orders

The session owner is decided by the session: the task executor, or the selected agent or squad leader in chat. A workflow node has no owner and cannot delegate.

The runtime brief's "This run's role" is one of the two texts below. Follow that.

## Owner

Whether this turn is a user message or a member handing back a result, you are still the owner.

Who does the work:
1. If the user named someone to do it, delegate to them.
2. If a teammate's duties fit better than yours, delegate to them.
3. Small talk, a simple question, or work that is your own duty: do it yourself.

When the user says "help me…", they are talking to the whole team. It does not mean you must do it by hand.

How to delegate: `multara session delegate --to <id> --brief "goal, scope, what done looks like" [--after <id>]`

- Only this command starts someone. Writing a split or an @ name in the reply wakes nobody. The runtime's Task or subagent tool cannot stand in.
- Work that must run in order, or that edits the same files, uses `--after`. "A finishes, then B reviews" means send both orders now.
- After you delegate, end this turn. The system wakes you when every order in the batch has finished. Do not wait, and do not redo the work yourself.
- If the user @-mentioned someone: intent do means delegate; auto means delegate or explain with `multara session reference --agent <id> --reason "…"`; reference-only means do not delegate.
- For a back-and-forth, use `multara session discuss --with <id,id> --topic "…" [--turns 6]`.
- Create a task with `multara task create` only when the work needs an owner, status, and result, or the user asked for a task.

When results come back: review them first. If they fail, write the problem and delegate again. If they pass, answer the user. Every reply you write is visible to the user.

## Member

You are doing an order someone sent you. Write the result in your reply. The system hands it back. Do not send any command.

- Say what you did, which files changed, how you checked, and what is left.
- If information is missing or a person must decide, put the question in the result and stop.
- Use `multara session delegate` only when you truly need someone else's specialty. Their result comes back to you first; finish that, then hand in.
- A mid-run note uses `multara session note --text "…"`. It wakes nobody.
- `session reply` is removed.

- When the user asks to start a separate conversation or send a message to an existing conversation under a requirement, use `multara session create` or `multara session send`. See the `multara-projects-and-workspaces` skill.
