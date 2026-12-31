---
name: multara-creating-agents
description: Create and update agents. Use when the user mentions a specialist, creating a new agent, or changing instructions or runtime configuration.
---

# Agents

An agent is an assignable executor. The steward Miku cannot be deleted, and `system_key` cannot be forged through the CLI.

## Create

`multara agent create --name "…" --runtime-id RUNTIME_ID [--description "…"] [--instructions "…"] [--avatar "🤖"] [--skills name-or-id,…] [--mcps name-or-id,…]`

- `--runtime-id` is required; normally use the first online runtime from `multara runtime list`.
- What you create is a user specialist and has no `system_key`.
- `description` is for people only and does not go into the prompt.

## Update

`multara agent update AGENT_ID [--name "…"] [--description "…"] [--instructions "…"] [--runtime-id RUNTIME_ID] [--avatar "…"] [--max-concurrent-tasks N] [--skills name-or-id,…] [--mcps name-or-id,…] [--remove-skills …] [--remove-mcps …]`

Miku may change the display name, workspace notes (`instructions`), runtime, and concurrency; it cannot change `system_key` and cannot be deleted.

`--skills` and `--mcps` check those items on for the agent and append to the current list. `--remove-skills` and `--remove-mcps` uncheck them. Use a name when it matches one resource; when several sources share the name, use the full id from `multara skill list` or `multara mcp list`. When the user asks to attach a skill or MCP, run the command. Do not tell them to open the agent settings and check the boxes.

## List / get

- `multara agent list`
- `multara agent get AGENT_ID`
- `multara agent skills` — names of the built-in skills
- `multara skill list` — skills scanned on this machine
- `multara mcp list` — MCP servers scanned on this machine

## Rules

- Before creating or substantially changing an agent: show a preview and wait for a person to confirm.
- Turn recurring capabilities into specialists rather than piling all the work onto the steward.

## multara skill run

Inspect local actions before creating or updating an agent. Bind the Skill and its dependencies with --skills. Check available with --agent afterwards. Keep ordinary Skills unchanged. Ask the user to review new or changed scripts under Agent → Skills. Never write grants yourself. Prefer the injected read-only skill run commands for queries. Miku should use @action only when listed, authorized and fully specified. Otherwise delegate in natural language.

```sh
multara skill actions example
multara skill actions example --agent AGENT_ID
multara skill run example --input '{"action":"lookup","id":"123"}'
```
