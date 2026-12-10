---
name: multara-extensions
description: 创建、修改、安装 Multara 用户级扩展。改扩展、写 multara-extension.json、ext scaffold、覆盖层或扩展页面时使用。
---

# 扩展

扩展是 `~/.multara/` 下的一个目录加 `multara-extension.json`。只做用户级，不读仓库里的 `.multara/extensions`。

## 目录

- `~/.multara/extensions/<id>@<version>/`：已安装，只读。不要往这里写文件。
- `~/.multara/extensions-dev/<name>/`：开发中或已分离，可写。
- `~/.multara/extension-data/<id>/`：覆盖层之外的 storage、日志、本扩展凭据。

## 命令

```bash
multara ext scaffold --id publisher.name --template view --dir <空目录> --title 名称
multara ext dev <目录>
multara ext validate <目录>
multara ext install github:owner/repo@tag --yes
multara ext list
multara ext override <id> agent <item> --json '{"userInstructions":"..."}'
multara ext fork <id>
multara ext restore-example
```

应用会内置 `multara.example`，每个扩展点都有一份示例，默认关闭。可以手动开关或卸载。卸掉后不会自动装回，用上面的命令或扩展页的「恢复示例扩展」装回，并保持关闭。

模板：`view`、`renderer`、`mcp`、`hook`、`command`、`agent-pack`、`workflow-node`、`runtime`。

## 修改规则

- 已安装扩展的智能体、skill、MCP：只能改名称、补充说明、启停、环境变量和设置。原始指令、SKILL.md、command 不能改。超出范围时先 `ext fork`。
- 开发中的扩展直接改目录，然后 `ext dev` 重新登记。
- 子进程不会继承 Multara 的环境变量。凭据用 `ext secret set`，不要写进清单。
- 页面不要用 localStorage。持久化走 `/__multara/storage/<key>`。
- 远程设备上，只有清单里 `remote: true` 的视图会打开，而且 iframe 不带 `allow-same-origin`。

## 清单最小示例

```json
{
  "id": "me.panel",
  "version": "0.1.0",
  "engines": { "multara": ">=1.0.0" },
  "permissions": [],
  "contributes": {
    "views": [{ "id": "main", "title": "面板", "location": "workbench.tab", "entry": "ui/panel.html", "remote": true }]
  }
}
```

id 必须是 `publisher.name`。设置键必须以 name 开头，例如 `panel.enabled`。会起子进程时必须声明 `process`。
