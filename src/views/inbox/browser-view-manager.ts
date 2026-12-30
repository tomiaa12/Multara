// One queue per host window. Separate panes may both be visible.
export class BrowserViewManager {
  private pending = new Map<symbol, { hide: boolean; run: () => Promise<void> }>();
  private running = false;

  request(owner: symbol, hide: boolean, run: () => Promise<void>) {
    this.pending.set(owner, { hide, run });
    if (this.running) return;
    this.running = true;
    queueMicrotask(() => void this.flush());
  }

  barrier(run: () => Promise<void>) {
    return new Promise<void>((resolve, reject) => {
      this.request(Symbol(), false, async () => { await run().then(resolve, reject); });
    });
  }

  private async flush() {
    while (this.pending.size) {
      const entries = [...this.pending];
      const [owner, job] = entries.find(([, task]) => task.hide) ?? entries[0]!;
      this.pending.delete(owner);
      try {
        await job.run();
      } catch (error) {
        console.error("[browser]", error);
      }
    }
    this.running = false;
  }
}

export const browserViews = new BrowserViewManager();
