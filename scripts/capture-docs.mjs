import { spawn } from "node:child_process"
import path from "node:path"
import { DOCS_LOCALES } from "./docs-locale.mjs"

const PORT = process.env.MULTARA_MOCK_PORT || "1422"
const BASE = `http://127.0.0.1:${PORT}`
const SCRIPTS = [
  "scripts/capture-docs-shots.mjs",
  "scripts/capture-docs-stories.mjs",
  "scripts/capture-docs-agents.mjs",
  "scripts/capture-docs-demo.mjs",
]

function sleep(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms))
}

async function isServerUp() {
  try {
    const response = await fetch(BASE, { method: "GET" })
    return response.ok
  } catch {
    return false
  }
}

async function waitForServer(child) {
  const started = Date.now()
  while (Date.now() - started < 60_000) {
    if (await isServerUp()) return
    if (child.exitCode != null) throw new Error(`mock 已退出 ${child.exitCode}`)
    await sleep(400)
  }
  throw new Error(`打不开 ${BASE}`)
}

function startMock() {
  const child = spawn("pnpm", ["exec", "vite", "--port", PORT, "--strictPort"], {
    cwd: path.resolve("."),
    stdio: ["ignore", "pipe", "pipe"],
    env: { ...process.env, MULTARA_MOCK: "1" },
    shell: true,
  })
  child.stdout?.on("data", (chunk) => process.stdout.write(String(chunk)))
  child.stderr?.on("data", (chunk) => process.stderr.write(String(chunk)))
  return child
}

function runScript(script, locale) {
  return new Promise((resolve, reject) => {
    const child = spawn(process.execPath, [script], {
      cwd: path.resolve("."),
      stdio: "inherit",
      env: { ...process.env, DOCS_LOCALE: locale, MULTARA_MOCK_PORT: PORT },
    })
    child.on("exit", (code) => {
      if (code === 0) resolve()
      else reject(new Error(`${script} ${locale} 退出 ${code}`))
    })
  })
}

function locales() {
  const value = process.env.DOCS_LOCALE
  if (!value) return DOCS_LOCALES
  if (!DOCS_LOCALES.includes(value)) throw new Error(`未知文档语言 ${value}`)
  return [value]
}

const alreadyUp = await isServerUp()
const mock = alreadyUp ? null : startMock()
if (mock) await waitForServer(mock)

try {
  for (const locale of locales()) {
    console.log(`\n== ${locale} ==`)
    for (const script of SCRIPTS) await runScript(script, locale)
  }
} finally {
  if (mock && mock.exitCode == null) mock.kill("SIGTERM")
}
