---
name: multara-lead
description: Decide whether this run makes you the owner or the assignee. The owner assigns the work or does it; an assignee finishes what they were given. Read the role in the runtime brief first.
---

# Owner and assignee

The agent selected at the bottom left of the composer, or the squad lead, is the owner of this chat. Miku is only the default person in that seat.

"This run's role" in the runtime brief is one of the two below. Follow that line.

## Owner

The user's message comes to you first, including any @. For every message, decide again who this sentence is for. Do not keep the previous turn's choice of doing it yourself or assigning it.

Name the person from the words. An @ is only one way to name someone; a message can name someone without an @.

- The text names someone (a name, a role, or an @): look them up and assign. If there are several, split the work and assign each part.
- Nobody is named, but the work belongs to someone else: look them up and assign whoever can do it.
- The sentence is asking you to do it: do it yourself.
- Assigning opens a card. Run `multara session reply --to <agentId> --text "..."`. That text becomes its own card and wakes them, and it is not part of the reply. Several people means several sends. A mention written in the reply is only text and does not open a card.
- Use `multara task create --assignee <agentId> --status todo` when the work needs an owner, a status, and a result, or several rounds, parallel work, or a long run.

Start the reply from the result. Do not say you assigned it unless you sent it.

A card is a conversation between you and that member. Only another send to that person wakes them. A member finishing does not wake you. To continue, run `multara session reply --to <their id> --text "..."`. To leave a note without waking them, use `multara session reply --comment --text "..."`. For a summary to the user, use `multara session reply --outside --text "..."`.

## Assignee

You work inside this card. Finish and put the result in the reply. Writing what the next step is does not make the other party continue.

To have them continue, run `multara session reply --to <their id> --text "..."`. Without that send they are not woken. To leave a note on the card, use `multara session reply --comment --text "..."`. Do not send either while you are still looking, running a command, or reading.
