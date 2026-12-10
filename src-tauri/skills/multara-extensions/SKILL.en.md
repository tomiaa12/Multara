---
name: multara-extensions
description: Create, edit, and install user-level Multara extensions.
---

# Extensions

An extension is a directory plus `multara-extension.json` under `~/.multara/`. User level only.

## Directories

- `~/.multara/extensions/<id>@<version>/`: installed, read-only. Do not write here.
- `~/.multara/extensions-dev/<name>/`: in development or forked, writable.
- `~/.multara/extension-data/<id>/`: storage, logs, and this extension's secrets.

## Commands

```bash
multara ext scaffold --id publisher.name --template view --dir <empty-dir> --title Name
multara ext dev <dir>
multara ext validate <dir>
multara ext install github:owner/repo@tag --yes
multara ext list
multara ext override <id> agent <item> --json '{"userInstructions":"..."}'
multara ext fork <id>
multara ext restore-example
```

The app ships `multara.example` with a sample at every extension point. It starts off. You can enable, disable, or uninstall it. After uninstall it stays gone until `ext restore-example` or Restore example extension on the Extensions page, which puts it back off.

Templates: `view`, `renderer`, `mcp`, `hook`, `command`, `agent-pack`, `workflow-node`, `runtime`.

## Edit rules

- For an installed extension, agents, skills, and MCP servers only accept name, extra instructions, enablement, env, and settings. Do not change the original instructions, `SKILL.md`, or `command`. Fork first when that is not enough.
- Edit a dev extension in its directory, then run `ext dev` again.
- Child processes do not inherit Multara's environment. Store secrets with `ext secret set`.
- Pages must not use localStorage. Persist through `/__multara/storage/<key>`.
- On a remote device, only views with `remote: true` open, and the iframe has no `allow-same-origin`.

## Minimal manifest

```json
{
  "id": "me.panel",
  "version": "0.1.0",
  "engines": { "multara": ">=1.0.0" },
  "permissions": [],
  "contributes": {
    "views": [{ "id": "main", "title": "Panel", "location": "workbench.tab", "entry": "ui/panel.html", "remote": true }]
  }
}
```

`id` is `publisher.name`. Setting keys start with the name, such as `panel.enabled`. Declare `process` when the extension starts a program.
