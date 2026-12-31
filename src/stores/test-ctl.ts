import { invoke } from "@tauri-apps/api/core";
import { onLocalEvent } from "../dev/dev-events";
import { remoteHostId } from "../services/remote-target";
import type { TestCommand } from "../views/testing/cli-control";

let started = false;
let pending = Promise.resolve();

export function startTestCtlWatch() {
  if (started) return;
  started = true;
  void onLocalEvent<TestCommand & { requestId: string }>("test-ctl", ({ payload }) => {
    if (!payload?.requestId) return;
    const reply = (result: object) => invoke("resolve_ui_outbound", { requestId: payload.requestId, result });
    pending = pending.then(async () => {
      if (remoteHostId()) throw Error("Switch the desktop to its local test runner before using test commands.");
      const { executeTestCommand } = await import("../views/testing/cli-control");
      const value = await executeTestCommand(payload);
      await reply({ ok: true, value });
    }).catch(async (error: unknown) => {
      await reply({
        ok: false,
        reason: "test.failed",
        message: error instanceof Error ? error.message : String(error),
      }).catch(() => undefined);
    });
  });
}
