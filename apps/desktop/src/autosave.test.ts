import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { Autosave, type SaveState } from "./autosave";

beforeEach(() => { vi.useFakeTimers(); });
afterEach(() => { vi.useRealTimers(); });

function editor() {
  const states: SaveState[] = [];
  const write = vi.fn<ConstructorParameters<typeof Autosave>[2]>(async (_, revision) => revision + 1);
  const checkReceipt = vi.fn<ConstructorParameters<typeof Autosave>[4]>(async () => false);
  const save = new Autosave("原文", 3, write, state => states.push(state), checkReceipt);
  return { save, write, states, checkReceipt };
}

it("debounces edits and skips a reverted draft", async () => {
  const { save, write } = editor();
  save.change("一");
  await vi.advanceTimersByTimeAsync(500);
  save.change("一二");
  await vi.advanceTimersByTimeAsync(649);
  expect(write).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(1);
  expect(write).toHaveBeenCalledWith("一二", 3, expect.any(String));
  save.change("");
  save.change("一二");
  expect(save.state).toEqual({ status: "clean", revision: 4 });
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
});

it("shares in-flight writes and drains the newest draft before either flush succeeds", async () => {
  const { save, write, states } = editor();
  let resolve!: (revision: number) => void;
  write.mockReturnValueOnce(new Promise(ok => { resolve = ok; }));
  save.change("一");
  const first = save.flush();
  save.change("二");
  const second = save.flush();
  save.change("三");
  expect(write).toHaveBeenCalledTimes(1);
  resolve(4);
  expect(await Promise.all([first, second])).toEqual([true, true]);
  expect(write).toHaveBeenCalledTimes(2);
  expect(write).toHaveBeenLastCalledWith("三", 4, expect.any(String));
  expect(states.filter(s => s.status === "clean")).toEqual([{ status: "clean", revision: 5 }]);
});

it("checks a lost receipt before undoing a committed write without applying it again", async () => {
  const { save, write, checkReceipt } = editor();
  checkReceipt.mockResolvedValueOnce(true);
  write.mockRejectedValueOnce(new Error("回执丢失"));
  save.change("可能已落盘");
  expect(await save.flush()).toBe(false);
  expect(save.state).toEqual({ status: "error", revision: 3, error: "回执丢失" });
  save.change("原文");
  expect(await save.flush()).toBe(true);
  expect(checkReceipt).toHaveBeenCalledWith(...write.mock.calls[0]!, "原文");
  expect(write).toHaveBeenLastCalledWith("原文", 4, expect.any(String));
  expect(write.mock.calls[1]![2]).not.toBe(write.mock.calls[0]![2]);
  expect(save.state).toEqual({ status: "clean", revision: 5 });
});

it("retries unchanged text with the original key when the transport fails", async () => {
  const { save, write, checkReceipt } = editor();
  write.mockRejectedValueOnce("回执丢失");
  save.change("继续保留的内容");
  expect(await save.flush()).toBe(false);
  expect(await save.flush()).toBe(true);
  expect(write.mock.calls[1]).toEqual(write.mock.calls[0]);
  expect(checkReceipt).not.toHaveBeenCalled();
});

it.each(["无法访问作品数据，请检查项目文件和磁盘空间。", "MIGRATION_COMMIT_UNKNOWN"])(
  "never writes an abandoned deletion after %s if it has no receipt", async error => {
    const { save, write, checkReceipt } = editor();
    write.mockRejectedValueOnce(error);
    save.change("");
    expect(await save.flush()).toBe(false);
    save.change("原文");
    expect(await save.flush()).toBe(true);
    expect(checkReceipt).toHaveBeenCalledWith(...write.mock.calls[0]!, "原文");
    expect(write).toHaveBeenCalledTimes(1);
    expect(save.state).toEqual({ status: "clean", revision: 3 });
  },
);

it.each(["PROJECT_BUSY", "MIGRATION_SQL_FAILED"])(
  "does not put an undone draft back on disk after an initial %s rejection", async error => {
    const { save, write } = editor();
    write.mockRejectedValueOnce(error);
    save.change("已撤回的内容");
    expect(await save.flush()).toBe(false);
    expect(save.state).toEqual({ status: "error", revision: 3, error });
    save.change("原文");
    await vi.runAllTimersAsync();
    expect(await save.flush()).toBe(true);
    expect(save.state).toEqual({ status: "clean", revision: 3 });
    expect(write).toHaveBeenCalledTimes(1);
  },
);

it("saves only the replacement draft after a rejected first write", async () => {
  const { save, write } = editor();
  write.mockRejectedValueOnce(new Error("PROJECT_BUSY"));
  save.change("已替换的内容");
  expect(await save.flush()).toBe(false);
  save.change("最新稿");
  await vi.runAllTimersAsync();
  expect(write.mock.calls.map(([text]) => text)).toEqual(["已替换的内容", "最新稿"]);
  expect(write).toHaveBeenLastCalledWith("最新稿", 3, expect.any(String));
  expect(write.mock.calls[1]![2]).not.toBe(write.mock.calls[0]![2]);
  expect(save.state).toEqual({ status: "clean", revision: 4 });
});

it("recognizes an undo made while a definitively rejected write is in flight", async () => {
  const { save, write } = editor();
  write.mockRejectedValueOnce("PROJECT_BUSY");
  save.change("已撤回的内容");
  const pending = save.flush();
  save.change("原文");
  expect(await pending).toBe(true);
  expect(save.state).toEqual({ status: "clean", revision: 3 });
  expect(write).toHaveBeenCalledTimes(1);
});

it("retains an uncertain commit across a busy retry before saving the latest draft", async () => {
  const { save, write, checkReceipt } = editor();
  write.mockRejectedValueOnce("MIGRATION_COMMIT_UNKNOWN");
  checkReceipt.mockRejectedValueOnce("PROJECT_BUSY").mockResolvedValueOnce(true);
  save.change("可能已落盘");
  expect(await save.flush()).toBe(false);
  save.change("最新稿");
  expect(await save.flush()).toBe(false);
  expect(save.state.status).toBe("error");
  expect(await save.flush()).toBe(true);
  expect(checkReceipt.mock.calls[0]).toEqual([...write.mock.calls[0]!, "原文"]);
  expect(checkReceipt.mock.calls[1]).toEqual(checkReceipt.mock.calls[0]);
  expect(write).toHaveBeenCalledTimes(2);
  expect(write).toHaveBeenLastCalledWith("最新稿", 4, expect.any(String));
  expect(save.state).toEqual({ status: "clean", revision: 5 });
});

it("does not mark a local undo clean after a revision conflict", async () => {
  const { save, write, checkReceipt } = editor();
  write.mockRejectedValue("REVISION_CONFLICT");
  checkReceipt.mockRejectedValue("REVISION_CONFLICT");
  save.change("与磁盘冲突");
  expect(await save.flush()).toBe(false);
  save.change("原文");
  expect(await save.flush()).toBe(false);
  expect(save.state).toEqual({ status: "error", revision: 3, error: "REVISION_CONFLICT" });
});

it("suspends pending timers and refuses to flush partial IME input", async () => {
  const { save, write } = editor();
  save.change("原文。");
  save.setComposing(true);
  save.change("原文。ni");
  await vi.runAllTimersAsync();
  expect(await save.flush()).toBe(false);
  expect(write).not.toHaveBeenCalled();
  save.change("原文。你");
  save.setComposing(false);
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
  expect(write).toHaveBeenCalledWith("原文。你", 3, expect.any(String));
});

it("interrupts an in-progress flush when composition starts and resumes on commit", async () => {
  const { save, write } = editor();
  save.change("一");
  const pending = save.flush();
  save.setComposing(true);
  save.change("一er");
  expect(await pending).toBe(false);
  expect(save.state).toEqual({ status: "dirty", revision: 4 });
  expect(write).toHaveBeenCalledTimes(1);
  save.change("一二");
  save.setComposing(false);
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenLastCalledWith("一二", 4, expect.any(String));
});

it("ignores late acknowledgements and stops draining after disposal", async () => {
  const { save, write, states } = editor();
  save.change("一");
  const pending = save.flush();
  save.change("二");
  save.dispose();
  expect(await pending).toBe(false);
  await vi.runAllTimersAsync();
  expect(write).toHaveBeenCalledTimes(1);
  expect(states.at(-1)?.status).toBe("saving");
});

it.each([null, "4", 3, 5, 4.5])("does not confirm a malformed chapter revision %j and replays the same request", async reply => {
  const { save, write, states } = editor();
  // Simulate malformed data at the IPC boundary despite invoke<number>().
  write.mockResolvedValueOnce(reply as number);
  save.change("末班船。");
  expect(await save.flushForExit()).toBe(false);
  expect(save.state).toEqual({ status: "error", revision: 3, error: "MIGRATION_COMMIT_UNKNOWN" });
  expect(states.some(state => state.status === "clean")).toBe(false);
  expect(await save.flushForExit()).toBe(true);
  expect(write.mock.calls[1]).toEqual(write.mock.calls[0]);
  expect(save.state).toEqual({ status: "clean", revision: 4 });
});

it.each([null, "false", 0, 1])("retains an unresolved command when its receipt check returns %j", async reply => {
  const { save, write, checkReceipt } = editor();
  save.change("丢回执的草稿");
  write.mockRejectedValueOnce("MIGRATION_COMMIT_UNKNOWN");
  expect(await save.flush()).toBe(false);
  save.change("原文");
  checkReceipt.mockResolvedValueOnce(reply as unknown as boolean).mockResolvedValueOnce(true);
  expect(await save.flushForExit()).toBe(false);
  expect(save.state).toEqual({ status: "error", revision: 3, error: "MIGRATION_COMMIT_UNKNOWN" });
  expect(write).toHaveBeenCalledTimes(1);
  expect(await save.flushForExit()).toBe(true);
  expect(checkReceipt.mock.calls[1]).toEqual(checkReceipt.mock.calls[0]);
  expect(write).toHaveBeenLastCalledWith("原文", 4, expect.any(String));
  expect(save.state).toEqual({ status: "clean", revision: 5 });
});
