import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Autosave } from "./autosave";

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

function editor() {
  const write = vi.fn(async (_text: string, revision: number, _key: string) => revision + 1);
  const stage = vi.fn(async (_text: string, _revision: number, _key: string) => {});
  const check = vi.fn(async () => false);
  const saver = new Autosave("原稿", 7, write, vi.fn(), check, 650, { write: stage, notify: vi.fn() });
  let reject!: (error: string) => void;
  write.mockImplementationOnce(() => new Promise<number>((_, fail) => { reject = fail; }));
  saver.change("初稿");
  return { saver, write, stage, check, reject: (error = "PROJECT_BUSY") => reject(error) };
}

it.each(["PROJECT_BUSY", "MIGRATION_SQL_FAILED"])(
  "resumes staging and idle save for the latest edit made before %s reached the editor", async error => {
    const { saver, write, stage, check, reject } = editor();
    await vi.advanceTimersByTimeAsync(650);
    const closing = saver.flush();
    saver.change("过渡稿");
    saver.change("最新稿");
    reject(error);
    expect(await closing).toBe(false);
    expect(saver.state).toEqual({ status: "error", revision: 7, error });
    await vi.advanceTimersByTimeAsync(180);
    expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "最新稿"]);
    expect(write).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(470);
    expect(write.mock.calls.map(([text, revision]) => [text, revision])).toEqual([["初稿", 7], ["最新稿", 7]]);
    expect(write.mock.calls[1]![2]).not.toBe(write.mock.calls[0]![2]);
    expect(check).not.toHaveBeenCalled();
    expect(saver.state).toEqual({ status: "clean", revision: 8 });
  },
);

it("retires the stale checkpoint when the in-flight edit was undone", async () => {
  const { saver, write, stage, reject } = editor();
  await vi.advanceTimersByTimeAsync(180);
  const saving = saver.flush();
  saver.change("原稿");
  reject();
  expect(await saving).toBe(false);
  expect(saver.state.status).toBe("error");
  await vi.advanceTimersByTimeAsync(180);
  expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "原稿"]);
  expect(saver.state).toEqual({ status: "clean", revision: 7 });
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
});

it("stages a rejected draft once if intermediate edits return to it, without retrying the save", async () => {
  const { saver, write, stage, reject } = editor();
  const saving = saver.flush();
  saver.change("改稿");
  saver.change("初稿");
  reject();
  expect(await saving).toBe(false);
  await vi.runAllTimersAsync();
  expect(stage).toHaveBeenCalledExactlyOnceWith("初稿", 7, expect.any(String));
  expect(write).toHaveBeenCalledTimes(1);
  expect(saver.state).toEqual({ status: "error", revision: 7, error: "PROJECT_BUSY" });
});

it.each(["ambiguous", "disposed", "abandoned", "composing"])(
  "does not schedule an unsafe write or checkpoint when %s", async scenario => {
    const { saver, write, stage, check, reject } = editor();
    const saving = saver.flush();
    if (scenario === "composing") saver.setComposing(true);
    saver.change("改稿");
    if (scenario === "disposed") saver.dispose();
    if (scenario === "abandoned") expect(await saver.abandon()).toBe(true);
    reject(scenario === "ambiguous" ? "MIGRATION_COMMIT_UNKNOWN" : "PROJECT_BUSY");
    expect(await saving).toBe(false);
    await vi.advanceTimersByTimeAsync(2000);
    expect(write).toHaveBeenCalledTimes(1);
    expect(stage).not.toHaveBeenCalled();
    expect(check).not.toHaveBeenCalled();
  },
);

async function blockedExit(error = "PROJECT_BUSY", draft = "最新稿") {
  const editorState = editor();
  const { saver, reject, stage, write } = editorState;
  await vi.advanceTimersByTimeAsync(650);
  saver.change(draft);
  const closing = saver.flushForExit();
  reject(error);
  expect(await closing).toBe(false);
  expect(saver.awaitingExitDecision).toBe(true);
  expect(await saver.flush()).toBe(false);
  await vi.advanceTimersByTimeAsync(5000);
  expect(saver.state).toEqual({ status: "error", revision: 7, error });
  expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿"]);
  expect(write.mock.calls.map(([text]) => text)).toEqual(["初稿"]);
  return editorState;
}

it.each(["PROJECT_BUSY", "MIGRATION_SQL_FAILED"])(
  "holds both timers after %s until the author chooses to keep editing", async error => {
    const { saver, write, stage } = await blockedExit(error);
    saver.cancelExit();
    expect(saver.awaitingExitDecision).toBe(false);
    await vi.advanceTimersByTimeAsync(180);
    expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "最新稿"]);
    expect(write).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(470);
    expect(write).toHaveBeenCalledTimes(2);
    expect(write).toHaveBeenLastCalledWith("最新稿", 7, expect.any(String));
    expect(saver.state).toEqual({ status: "clean", revision: 8 });
  },
);

it("discards only the existing checkpoint, never the newer manuscript on a delayed exit", async () => {
  const { saver, write, stage } = await blockedExit();
  expect(await saver.abandon()).toBe(true);
  saver.cancelExit(); // Even if the host cannot close, the discarded write is not resumed.
  await vi.runAllTimersAsync();
  expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "原稿"]);
  expect(write).toHaveBeenCalledTimes(1);
});

it("explicit retry flushes exactly the newest text and retires the hold", async () => {
  const { saver, write, stage } = await blockedExit();
  expect(await saver.flushForExit()).toBe(true);
  expect(saver.awaitingExitDecision).toBe(false);
  await vi.runAllTimersAsync();
  expect(stage).toHaveBeenCalledTimes(1);
  expect(write.mock.calls.map(([text]) => text)).toEqual(["初稿", "最新稿"]);
  expect(saver.state).toEqual({ status: "clean", revision: 8 });
});

it("restages the latest text without carrying a deferred save over to a subsequent failed close", async () => {
  const { saver, write, stage } = await blockedExit();
  write.mockRejectedValueOnce("PROJECT_BUSY");
  expect(await saver.flushForExit()).toBe(false);
  saver.cancelExit();
  await vi.runAllTimersAsync();
  expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "最新稿"]);
  expect(write).toHaveBeenCalledTimes(2);
  expect(saver.state).toEqual({ status: "error", revision: 7, error: "PROJECT_BUSY" });
});

it.each(["MIGRATION_COMMIT_UNKNOWN", "REVISION_CONFLICT", "transport"])(
  "cancel after %s never retries an unresolved command or bypasses its receipt", async error => {
    const { saver, write, check, stage } = await blockedExit(error);
    saver.cancelExit();
    await vi.runAllTimersAsync();
    expect(check).not.toHaveBeenCalled();
    expect(stage).toHaveBeenCalledTimes(1);
    expect(write).toHaveBeenCalledTimes(1);
    check.mockResolvedValueOnce(true);
    expect(await saver.flushForExit()).toBe(true);
    expect(check).toHaveBeenCalledWith(...write.mock.calls[0]!, "原稿");
    expect(write).toHaveBeenLastCalledWith("最新稿", 8, expect.any(String));
  },
);

it("continues a blocked undo by retiring the stale checkpoint without writing a revision", async () => {
  const { saver, stage, write } = await blockedExit("PROJECT_BUSY", "原稿");
  saver.cancelExit();
  await vi.runAllTimersAsync();
  expect(stage.mock.calls.map(([text]) => text)).toEqual(["初稿", "原稿"]);
  expect(write).toHaveBeenCalledTimes(1);
  expect(saver.state).toEqual({ status: "clean", revision: 7 });
});

it("leaves an unchanged failed draft for manual retry but accepts later edits", async () => {
  const { saver, write, stage } = await blockedExit("PROJECT_BUSY", "初稿");
  saver.cancelExit();
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
  expect(stage).toHaveBeenCalledTimes(1);
  saver.change("继续写作");
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenLastCalledWith("继续写作", 7, expect.any(String));
});

it.each(["composing", "disposed"])("does not release a stale or intermediate draft while %s", async mode => {
  const { saver, stage, write } = await blockedExit();
  if (mode === "disposed") saver.dispose();
  else saver.setComposing(true);
  saver.change("继续xie");
  saver.cancelExit();
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
  expect(stage).toHaveBeenCalledTimes(1);
  if (mode === "composing") {
    saver.change("继续写");
    saver.setComposing(false);
    await vi.runAllTimersAsync();
    expect(write).toHaveBeenLastCalledWith("继续写", 7, expect.any(String));
  }
});
