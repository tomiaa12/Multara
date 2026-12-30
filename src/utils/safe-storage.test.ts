import { expect, it, vi } from "vitest";
import { appStorage, flushStorage, storageKeys, useDatabaseStorage } from "./safe-storage";

it("batches changes and writes them in order", async () => {
  const batches: Record<string, string | null>[] = [];
  useDatabaseStorage({ "multara.a": "1" }, async (changes) => {
    batches.push(changes);
  });
  expect(appStorage.getItem("multara.a")).toBe("1");

  appStorage.setItem("multara.a", "1");
  await flushStorage();
  expect(batches).toEqual([]);

  appStorage.setItem("multara.b", "2");
  appStorage.removeItem("multara.a");
  await flushStorage();
  expect(batches).toEqual([{ "multara.b": "2", "multara.a": null }]);
  expect(storageKeys()).toEqual(["multara.b"]);
});

it("retries a failed write with the next change", async () => {
  const error = vi.spyOn(console, "error").mockImplementation(() => {});
  const save = vi.fn().mockRejectedValueOnce(new Error("busy")).mockResolvedValue(undefined);
  useDatabaseStorage({}, save);
  appStorage.setItem("multara.a", "1");
  await flushStorage();
  appStorage.setItem("multara.b", "2");
  await flushStorage();
  expect(save).toHaveBeenLastCalledWith({ "multara.a": "1", "multara.b": "2" });
  error.mockRestore();
});
