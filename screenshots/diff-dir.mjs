// 临时自查脚本：逐张比较两个目录里同名 PNG 的像素差异
import { chromium } from "playwright";
import { readdir, readFile } from "node:fs/promises";
import path from "node:path";

const [, , dirA, dirB] = process.argv;
const browser = await chromium.launch({ headless: true, channel: "chrome" });
const page = await browser.newPage();
for (const name of (await readdir(dirA)).filter((file) => file.endsWith(".png"))) {
  const a = (await readFile(path.join(dirA, name))).toString("base64");
  let b;
  try {
    b = (await readFile(path.join(dirB, name))).toString("base64");
  } catch {
    console.log(`${name}: missing`);
    continue;
  }
  const result = await page.evaluate(async ([a, b]) => {
    const load = (src) => new Promise((resolve) => { const img = new Image(); img.onload = () => resolve(img); img.src = `data:image/png;base64,${src}`; });
    const [ia, ib] = await Promise.all([load(a), load(b)]);
    if (ia.width !== ib.width || ia.height !== ib.height) return { size: `${ia.width}x${ia.height} vs ${ib.width}x${ib.height}` };
    const read = (img) => { const c = document.createElement("canvas"); c.width = img.width; c.height = img.height; const ctx = c.getContext("2d"); ctx.drawImage(img, 0, 0); return ctx.getImageData(0, 0, c.width, c.height).data; };
    const da = read(ia); const db = read(ib);
    let diff = 0; let minY = Infinity; let maxY = -1; let minX = Infinity; let maxX = -1;
    for (let i = 0; i < da.length; i += 4) {
      if (Math.abs(da[i] - db[i]) + Math.abs(da[i + 1] - db[i + 1]) + Math.abs(da[i + 2] - db[i + 2]) > 30) {
        diff++;
        const p = i / 4; const y = Math.floor(p / ia.width); const x = p % ia.width;
        minY = Math.min(minY, y); maxY = Math.max(maxY, y); minX = Math.min(minX, x); maxX = Math.max(maxX, x);
      }
    }
    return { diff, box: diff ? `${minX},${minY}-${maxX},${maxY}` : "" };
  }, [a, b]);
  console.log(`${name}: ${JSON.stringify(result)}`);
}
await browser.close();
