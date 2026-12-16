import { execFileSync } from "node:child_process";
import { copyFileSync, mkdtempSync, readdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const NOTES = "本地优先的多智能体开发工作区。";

function walk(dir, acc = []) {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) walk(path, acc);
    else acc.push(path);
  }
  return acc;
}

function kindOf(name) {
  if (name.endsWith(".app.tar.gz.sig")) return "tarSig";
  if (name.endsWith(".app.tar.gz")) return "tar";
  if (name.endsWith("-setup.exe.sig")) return "exeSig";
  if (name.endsWith("-setup.exe")) return "exe";
  if (name.endsWith(".dmg")) return "dmg";
  return null;
}

function archFromPath(filePath) {
  if (filePath.includes("aarch64")) return "aarch64";
  if (filePath.includes("x86_64") || filePath.includes("x64")) return "x64";
  throw new Error(`无法从路径判断架构：${filePath}`);
}

// 与 tauri-action@v0 的上传名对齐：dmg/exe 用打包原名，app.tar.gz 补上架构。
export function releaseAssetName(filePath) {
  const name = basename(filePath);
  if (!name.endsWith(".app.tar.gz") && !name.endsWith(".app.tar.gz.sig")) return name;
  const suffix = name.endsWith(".sig") ? ".app.tar.gz.sig" : ".app.tar.gz";
  const product = name.slice(0, -suffix.length);
  return `${product}_${archFromPath(filePath)}${suffix}`;
}

export function collectReleaseFiles(root) {
  const grouped = { exe: [], exeSig: [], dmg: [], tar: [], tarSig: [] };
  for (const filePath of walk(root)) {
    const kind = kindOf(basename(filePath));
    if (kind) grouped[kind].push(filePath);
  }
  const missing = Object.entries(grouped)
    .filter(([, files]) => files.length === 0)
    .map(([kind]) => kind);
  if (missing.length > 0) {
    throw new Error(`Windows 和 macOS 的安装包还没齐，缺少：${missing.join(", ")}`);
  }
  for (const [kind, files] of Object.entries(grouped)) {
    if (files.length > 1) {
      throw new Error(`${kind} 有多份文件，不确定该发布哪一份：\n${files.join("\n")}`);
    }
  }
  return {
    exe: grouped.exe[0],
    exeSig: grouped.exeSig[0],
    dmg: grouped.dmg[0],
    tar: grouped.tar[0],
    tarSig: grouped.tarSig[0],
  };
}

export function buildLatestJson(tag, files) {
  const version = tag.replace(/^v/i, "");
  const base = `https://github.com/tomiaa12/Multara/releases/download/${tag}`;
  const exeName = releaseAssetName(files.exe);
  const tarName = releaseAssetName(files.tar);
  const exeSig = readFileSync(files.exeSig, "utf8").trim();
  const tarSig = readFileSync(files.tarSig, "utf8").trim();
  const exe = { signature: exeSig, url: `${base}/${exeName}` };
  const mac = { signature: tarSig, url: `${base}/${tarName}` };
  return {
    version,
    notes: NOTES,
    pub_date: new Date().toISOString(),
    platforms: {
      "windows-x86_64": exe,
      "windows-x86_64-nsis": exe,
      "darwin-aarch64": mac,
      "darwin-aarch64-app": mac,
    },
  };
}

function gh(args) {
  return execFileSync("gh", args, { encoding: "utf8" });
}

function stageAssets(files) {
  const dir = mkdtempSync(join(tmpdir(), "multara-release-"));
  return files.map((filePath) => {
    const dest = join(dir, releaseAssetName(filePath));
    copyFileSync(filePath, dest);
    return dest;
  });
}

function releaseHasBoth(names) {
  return names.some((name) => name.endsWith(".dmg")) && names.some((name) => name.endsWith("-setup.exe"));
}

function publish(tag, assetDir) {
  if (!/^v\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.-]+)?$/.test(tag)) {
    throw new Error(`无效 tag：${tag}`);
  }
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo) throw new Error("缺少 GITHUB_REPOSITORY");

  const files = collectReleaseFiles(assetDir);
  const latestPath = join(assetDir, "latest.json");
  writeFileSync(latestPath, `${JSON.stringify(buildLatestJson(tag, files), null, 2)}\n`);
  const payload = [files.exe, files.exeSig, files.dmg, files.tar, files.tarSig, latestPath];

  const releases = JSON.parse(gh(["api", "--paginate", `repos/${repo}/releases?per_page=100`]));
  const sameTag = releases.filter((release) => release.tag_name === tag);
  let target = sameTag.find((release) => !release.draft) ?? sameTag.find((release) => release.draft);
  let created = false;
  if (!target) {
    // tag 已经存在。target_commitish 只接受分支或提交 SHA，传 tag 名会 422。
    target = JSON.parse(
      gh([
        "api",
        "--method",
        "POST",
        `repos/${repo}/releases`,
        "-f",
        `tag_name=${tag}`,
        "-f",
        `name=Multara ${tag}`,
        "-f",
        `body=${NOTES}`,
        "-F",
        "draft=true",
        "-F",
        "prerelease=false",
      ]),
    );
    created = true;
  }

  // 同一个 tag 上如果还挂着另一张草稿，上传会不知道进哪一张。安装包已经在本地，先删掉多余的那张。
  for (const extra of sameTag) {
    if (extra.id === target.id) continue;
    gh(["api", "--method", "DELETE", `repos/${repo}/releases/${extra.id}`]);
  }

  try {
    gh(["release", "upload", tag, ...stageAssets(payload), "--clobber", "--repo", repo]);
    const fresh = JSON.parse(gh(["release", "view", tag, "--repo", repo, "--json", "id,isDraft,assets"]));
    const names = fresh.assets.map((asset) => asset.name);
    if (!releaseHasBoth(names)) {
      throw new Error(`Release 仍缺少 exe 或 dmg：${names.join(", ")}`);
    }
    if (fresh.isDraft) {
      gh(["release", "edit", tag, "--repo", repo, "--draft=false", "--title", `Multara ${tag}`, "--notes", NOTES]);
    }
    console.log(`published ${tag} -> https://github.com/${repo}/releases/tag/${tag}`);
  } catch (error) {
    if (created) gh(["api", "--method", "DELETE", `repos/${repo}/releases/${target.id}`]);
    throw error;
  }
}

const check = process.argv[2] === "--check";
const tag = check ? process.argv[3] : process.argv[2];
const assetDir = check ? process.argv[4] : process.argv[3];
if (!tag || !assetDir) {
  throw new Error("用法：node scripts/publish-github-release.mjs [--check] <tag> <asset-dir>");
}
if (check) {
  const files = collectReleaseFiles(assetDir);
  const named = Object.fromEntries(
    Object.entries(files).map(([key, filePath]) => [key, releaseAssetName(filePath)]),
  );
  console.log(JSON.stringify({ named, latest: buildLatestJson(tag, files) }, null, 2));
} else {
  publish(tag, assetDir);
}
