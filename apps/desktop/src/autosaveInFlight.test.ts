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

it.each(["unchanged", "ambiguous", "disposed", "abandoned", "composing"])(
  "does not schedule an unsafe write or checkpoint when %s", async scenario => {
    const { saver, write, stage, check, reject } = editor();
    const saving = saver.flush();
    if (scenario === "composing") saver.setComposing(true);
    saver.change("改稿");
    if (scenario === "unchanged") saver.change("初稿");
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
