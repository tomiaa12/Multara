---
name: multara-extensions
description: 建立、修改、安裝 Multara 使用者級擴充。
---

# 擴充

擴充是 `~/.multara/` 下的一個目錄加 `multara-extension.json`。只做使用者級。

- `extensions/<id>@<version>/`：已安裝，只讀。
- `extensions-dev/<name>/`：開發中或已分離，可寫。
- `extension-data/<id>/`：storage、日誌、這個擴充自己的憑據。

```bash
multara ext scaffold --id publisher.name --template view --dir <空目錄> --title 名稱
multara ext dev <目錄>
multara ext install github:owner/repo@tag --yes
multara ext fork <id>
multara ext restore-example
```

內建 `multara.example`，每個擴充點都有示例，預設關閉。卸掉後不會自動裝回，用 `ext restore-example` 或擴充頁的「恢復示例擴充」裝回，並保持關閉。

已安裝擴充只能改名稱、補充說明、啟停、環境變數和設定。要改原始指令或 SKILL.md，先 `ext fork`。頁面不要用 localStorage，改走 `/__multara/storage/<key>`。遠端只開啟 `remote: true` 的視圖，iframe 不帶 `allow-same-origin`。
