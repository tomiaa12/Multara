# Local Skill actions

Each local Skill can describe its Node entry point in `actions.json` beside `SKILL.md`.
Use `multara skill actions example [--agent AGENT_ID]` to inspect actions without running code.
Approve or revoke the script under Agent → Skills. Only a matching local grant enables execution.
Installing a Skill alone does not authorize a process to run.

```json
{
  "script": "index.mjs",
  "sha256": "<lowercase SHA-256 of scripts/index.mjs>",
  "dependencies": [],
  "guide": "Summarize the selected project with a topic.",
  "actions": {
    "summary": {
      "required": ["project", "topic"],
      "readOnly": true,
      "projectContext": true
    }
  }
}
```

The desktop app data file `delegation-actions.json` is an array of grants.
Each grant contains the assigned agent ID in `agent`, the local Skill folder name in
`skill`, the absolute Node executable in `node` and the digest of `actions.json`
in `manifest_sha256`. Review the entry point, imports and manifest before granting
access. The platform checks the entry point digest. A Skill must check the integrity
of any other code it loads. All listed dependencies must also be enabled and
assigned to the same agent.

For a read-only action, call
`multara skill run example --input '{"action":"summary","project":"PROJECT_ID","topic":"changes"}'`.
The registered script receives `run-json` and a JSON argument. The runtime supplies
`MULTARA_PROJECT_CONTEXT` only for actions requesting it. It contains the project
ID, note and workspace records. A run can only request a linked project.
The Skill validates parameter types and enforces its own read-only behavior.
The read-only declaration does not sandbox the Node process.

Miku can include `"_skill":"example"` to disambiguate actions with the same name.
The lead can request an action in a direct delegation by starting the brief with
`@action ` and one JSON object. This route also requires permission bypass mode,
a top-level delegation with no prerequisites and a non-plan run. Other requests
use ordinary agent execution.

Return a single JSON object on stdout. The result must fit in 64 KiB for delegated
execution. Return `ok: true` on success or `ok: false` with an error on failure.
An optional display object provides a table while retaining the raw result for agents.

```json
{
  "ok": true,
  "display": {
    "type": "table",
    "title": "Summary",
    "columns": ["Item", "Count"],
    "rows": [["Files", 3]],
    "links": [],
    "notes": []
  }
}
```
