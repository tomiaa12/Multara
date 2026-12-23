import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { createInterface } from "node:readline";
import assert from "node:assert/strict";
const server = createServer((req, res) => {
  res.setHeader("Content-Type", "text/html");
  if (req.url === "/slider") {
    res.end(`<meta charset="utf-8"><div id="knob" style="position:absolute;left:20px;top:80px;width:48px;height:48px;background:#06c"></div>
      <script>
        let start = null;
        knob.addEventListener("touchstart", (e) => { start = e.touches[0].clientX; e.preventDefault(); }, { passive: false });
        knob.addEventListener("touchmove", (e) => {
          if (start == null) return;
          const x = Math.max(0, e.touches[0].clientX - start);
          knob.style.transform = "translateX(" + x + "px)";
          if (x > 160) document.body.textContent = "滑动成功";
        }, { passive: false });
      </script>`);
    return;
  }
  if (req.url === "/login") {
    res.end(`<meta charset="utf-8"><input type="tel" id="phone" placeholder="请输入手机号码">
      <input type="checkbox" id="check"><button id="send">获取验证码</button>
      <script>
        send.onclick=()=>{
          if(!/^100[0-9]{8}$/.test(phone.value)||!check.checked)return;
          document.body.innerHTML='<input placeholder="验证码" id="code">';
          code.oninput=()=>{if(code.value==='123456')document.body.textContent='登录成功'}
        }
      </script>`);
    return;
  }
  res.end(
    `<button onclick="localStorage.clicked='yes';this.textContent='Done'">Start</button><script>if(localStorage.clicked)document.querySelector('button').textContent='Done'</script>`,
  );
});
server.listen(0, "127.0.0.1", async () => {
  const sessions = [];
  function session() {
    const child = spawn(process.execPath, ["src-tauri/src/testing.cjs"], {
      stdio: ["pipe", "pipe", "inherit"],
    });
    sessions.push(child);
    const lines = createInterface({ input: child.stdout })[
      Symbol.asyncIterator
    ]();
    return async (op, value) => {
      child.stdin.write(JSON.stringify({ op, value }) + "\n");
      const result = JSON.parse((await lines.next()).value);
      assert.ok(!result.error, result.error);
      assert.ok(result.image.startsWith("iVBOR"));
      if (op === "click")
        assert.ok(
          result.point.length === 2 &&
            result.point.every((x) => x >= 0 && x <= 1),
        );
      return result.tree;
    };
  }
  try {
    const a = session(),
      b = session(),
      url = "http://127.0.0.1:" + server.address().port;
    assert.match(await a("open", url), /Start/);
    assert.match(await a("click", "Start"), /Done/);
    assert.match(await b("open", url), /Start/);
    assert.match(await a("snapshot"), /Done/);
    const login = session();
    const tree = await login("open", url + "/login");
    assert.match(tree, /@e1 field "请输入手机号码"/);
    assert.match(await login("fill", "请输入手机号码=10000000000"), /filled/);
    assert.match(await login("fill", "@e1=10000000001"), /filled/);
    assert.match(await login("click", "@e2"), /checked/);
    const otp = await login("click", "获取验证码");
    const match = otp.match(/field "验证码" centre=\((\d+),(\d+)\)/);
    assert.ok(match);
    await login("tap", match.slice(1).join(" "));
    assert.match(await login("type", "123456"), /登录成功/);
    const slider = session();
    await slider("open", url + "/slider");
    await slider("tap", "44 104");
    assert.doesNotMatch(await slider("snapshot"), /滑动成功/);
    await slider("swipe", "44 104 240 104");
    assert.match(await slider("snapshot"), /滑动成功/);
    console.log("Local form test passed");
    console.log("Slider swipe passed");
    console.log("Two isolated browser sessions passed");
  } finally {
    sessions.forEach((child) => child.stdin.end());
    server.close();
  }
});
