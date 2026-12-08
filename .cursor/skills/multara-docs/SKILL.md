---
name: multara-docs
description: >-
  写 Multara 文档站，或重截 docs 首页和文档用的界面截图、录屏。用户说写文档、docs、
  文档导航、侧栏目录、截图、录屏、重新截图、docs:capture 时使用。截图和录屏只跑仓库里的脚本，
  不手截、不另写一套。
---

# 文档站

文档在 `docs/`，VitePress。首页是产品介绍（`docs/.vitepress/theme/home/`），不进文档目录。其余页用默认主题。

## 导航

顶部栏目是：介绍、需求开发、智能体、集成、多设备。左侧用 VitePress 自带侧栏，全部是一级菜单：介绍、运行时、Skills & MCP、智能体、小队、任务、需求开发、集成、设备、多设备。点进任意一栏都显示这份目录，不要按栏目拆成不同侧栏，也不要再套一层分组。

用 VitePress 自带的 `nav`、`sidebar`、`socialLinks`（GitHub）和 `locales` 翻译菜单。不要再自绘顶栏或侧栏，也不要在文档页放首页那个语言按钮。

栏目、链接和五种语言的文案只写在 `docs/.vitepress/theme/home/docs-outline.ts`，由 `docsTheme()` 填进 `docs/.vitepress/config.ts` 的 `locales`。简体中文是根语言，其余语言的目录是 `en/`、`zh-TW/`、`ja/`、`ko/`。页面用 `<DocPage page="..." />`。首页和文档的语言都跟地址走：简体中文是 `/`，其余是 `/en/`、`/zh-TW/`、`/ja/`、`/ko/`。首页右上角切换要 `router.go` 到对应语言的同一路径，不要只改本地记录。

## 截图和录屏

界面图和录像只从 mock 界面重新截，写到 `docs/public/shots/<语言>/`。下次界面变了，在仓库根目录执行：

```bash
npm run docs:capture
```

`pnpm docs:capture` 是同一条脚本。默认五种语言都截。只截一种：

```bash
# PowerShell
$env:DOCS_LOCALE = "zh-CN"; npm run docs:capture
```

脚本会自己拉起 `MULTARA_MOCK=1` 的 Vite（端口 `1422`，可用 `MULTARA_MOCK_PORT` 改）。1422 上已经有 mock 就复用，结束时不关掉别人起的进程。

入口是 `scripts/capture-docs.mjs`，按顺序跑：

| 脚本 | 产物 |
| --- | --- |
| `scripts/capture-docs-shots.mjs` | `projects.png` `projects-chat.png` `runtimes.png` `workbench.png` `device-page.png` `device-source.png` `agents.png` `tasks.png` `squad.png` |
| `scripts/capture-docs-stories.mjs` | `inbox.png` `skills.png` `skills-copy.png` `mcp.png` `mcp-copy.png` `bubble-skill.png` `bubble-mcp.png` `bubble-agent.png` `agent-created.png` `agent-instructions.png` `agent-skills.png` `agent-mcp.png` `agent-skills-on.png` `bubble-squad.png` `squad-created.png` `squad-instructions.png` `squad-leader.png` `task-create.png` `task-properties.png` `task-browser.png` `task-canvas.png` `task-terminal.png` `task-changes.png` `task-uncommitted.png` `task-files.png` `req-create.png` `req-agent.png` `req-bubble.png` `req-merge.png` `req-conflict.png` `req-handoff.png` `channel-list.png` `channel-users.png` `channel-groups.png` `channel-grant.png` `channels.png` `device-host.png` `device-pair.png` `device-add.png` `remote.png` `device-web.png` `screen-phone.png` `screen-tablet.png` |
| `scripts/capture-docs-agents.mjs` | `agents.webm` 和海报 |
| `scripts/capture-docs-demo.mjs` | `workbench.webm` 和 `workbench.cues.json` |

界面文案、路由或选择器变了，改这些脚本和 `scripts/docs-locale.mjs`，不要另写截图脚本，也不要手改 `docs/public/shots/` 里的 png、webm。用户没要求重截时，不要主动跑全量；全量含五种语言的两段录像，耗时长。
