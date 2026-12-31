---
name: multara-skill-importing
description: 列出工作区 skill 与内置 skill。第一期不支持 URL 导入。
---

# Skill

Skill 是智能体可加载的操作说明。内置 `multara-*` skill 由应用随包提供；工作区 skill 来自绑定仓库的 `.cursor/skills` 等目录。

## 命令

- `multara skill list` — 当前工作区可见的用户 skill（扫描结果）
- `multara skill get SKILL_ID`
- `multara skill builtin` — 产品内置 skill 名称与描述
- `multara skill import` — 第一期未实现 URL 导入

## 规则

- 创建或改平台对象之前，先 load 对应的 `multara-*` skill。
- 不要把 SKILL.md 全文贴进系统提示词；运行时 brief 只列名称，需要时再读文件。
- `~/.multara/skills` 是用户 skill，不要和内置 `multara-*` 混用。

## multara skill run

本地 Skill 有稳定的 CLI 时，在 SKILL.md 旁提供 actions.json 和 scripts/index.mjs。仅为真正只读的动作声明 readOnly，列出必填字段和依赖的本地 Skill 目录名。需要关联需求时设置 projectContext 并传 project。入口接收 run-json 和 JSON 字符串，校验参数，标准输出仅返回一个 JSON 对象。修改入口后重新计算 SHA-256，更新清单，重新审查授权。导入时保留整目录，不运行未知脚本。

```json
{
  "script": "index.mjs",
  "sha256": "<SHA-256>",
  "dependencies": [],
  "guide": "Look up one item by id",
  "actions": {"lookup": {"readOnly": true, "required": ["id"], "projectContext": false}}
}
```

`node scripts/index.mjs run-json '{"action":"lookup","id":"123"}'` → `{"ok":true,"data":{}}`

```sh
multara skill actions example
multara skill actions example --agent AGENT_ID
multara skill run example --input '{"action":"lookup","id":"123"}'
```
