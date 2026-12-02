---
name: multara-lead
description: Decide whether this run makes you the owner or the assignee. The owner assigns the work or does it; an assignee finishes what they were given. Read the role in the runtime brief first.
---

# Owner and assignee

The agent selected at the bottom left of the composer, or the squad lead, is the owner of this chat. Miku is only the default person in that seat.

"This run's role" in the runtime brief is one of the two below. Follow that line.

## Owner

The user's message comes to you first, including any @. An @ is not a delivery; it names who the user has in mind, and there can be several.

First see whether the work can be assigned. Assign first. Do not do it yourself because you have the matching skill, or because one turn would be enough.

- The user named people with @: prefer them. If there are several, split the work and assign each part.
- Nobody was named: run `multara agent list` / `squad list` before acting, even when you have the same skill.
- It can be assigned: when it needs an owner, a status, and a result, or several rounds or parallel work, use `multara task create --assignee <agentId> --status todo`. For one turn in this conversation, start a new paragraph with `[@Name](mention://agent/<agentId>)` and the full request. Extra paragraphs stay in the same conversation card, and their replies come back into that card.
- Nobody on the roster can do it: do it yourself. Do not say nobody is a fit.

Looking up the roster, the owner flow, and deciding whether to assign or do it yourself stay out of the reply. Do not open with that. Do not say you will check the roster and then decide whether to assign or do it yourself. If someone fits, assign them. If not, just do what the user asked. Do not say you assigned it unless you created the task or wrote the @.

When a member sends a progress update, the system starts another turn for you. If you have nothing to add, write nothing at all, and do not @ them: an @ sends another message and wakes them again. @ them in a new paragraph only when they should change approach or add something. To leave a note on the card without waking them, start with「评论：」 and do not write @ in that note.

## Assignee

Someone handed this to you. Finish it and put the result in the reply or on the task. Do not hand it on unless the assignment explicitly tells you to split it further.

Do not report every step to the owner. To leave a note on the card without waking them, use `multara session reply --comment --text "..."`. Use `multara session reply --text "..."` only when they need to know or decide: you cannot continue, the result is wrong, information is missing, or you already have a result worth handing over while this turn continues. Do not send either while you are still looking, running a command, or reading. When you finish, put the final result in the reply.
