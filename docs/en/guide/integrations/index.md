---
title: Integrations
prev: false
next: false
---

# Integrations

Chats you already use can hand work to an agent. Feishu, Telegram, and WeChat can be connected here, along with Slack, DingTalk, WeCom, and QQ.

![Choose a platform to connect](/shots/en/channels.png)

## After it is connected

Each integration has its own switches. With group chat on, a group message comes in only when someone @s the bot. WeChat is direct messages only, with no groups.

While pairing is required, the card shows a pairing code. The other person sends that code in the chat and is bound. Each code works once, then it is replaced. Turn pairing off and anyone who sends a message is authorized.

![Feishu, Telegram, and WeChat, with pairing codes](/shots/en/channel-list.png)

## Permissions

Default permissions apply to someone new. They can limit which requirements are visible, and whether that person can create tasks or edit files in a workspace. Feishu can also allow reading docs, editing docs, and reading bases.

An authorized user or a group can be tightened further.

![Default permissions](/shots/en/channel-grant.png)

## Authorized users

People who finish pairing show up under authorized users. Assign each person an agent or a squad, and later messages from that person go there. Without an assignment, they get a setup prompt.

![Assign an agent to an authorized user](/shots/en/channel-users.png)

## Groups

A group can name its own agent and permissions, and that choice wins over the person who spoke. Leave it unset and the speaker's own setup is used. On Feishu, “Fetch groups” pulls in groups the bot is already in. On other platforms, the group appears after someone @s the bot there.

![A group with its own agent](/shots/en/channel-groups.png)
