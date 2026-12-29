export interface SaveState {
  status: "clean" | "dirty" | "saving" | "error";
  revision: number;
  error?: string;
}

type Write = (text: string, expectedRevision: number, commandId: string) => Promise<number>;
type CheckReceipt = (text: string, expectedRevision: number, commandId: string, previous: string) => Promise<boolean>;
export type RecoveryState = { length: number } | { error: string } | null;
interface Checkpoint {
  write: (text: string, expectedRevision: number, commandId: string) => Promise<void>;
  notify: (checkpoint: RecoveryState) => void;
}

/** One coordinator per open document. Flush before switching documents or disposing. */
export class Autosave {
  private saved: string;
  private draft: string;
  private readonly write: Write;
  private readonly notify: (state: SaveState) => void;
  private readonly delayMs: number;
  private current: SaveState;
  private timer?: ReturnType<typeof setTimeout>;
  private stageTimer?: ReturnType<typeof setTimeout>;
  private staging?: Promise<boolean>;
  // An older or unacknowledged checkpoint still needs retirement on undo,
  // but it does not prove the current draft can be recovered.
  private buffer: "none" | "possible" | { text: string } = "none";
  private manualRetry?: { text: string; error: string };
  private composing = false;
  private disposed = false;
  // Resuming after a rejected exit may owe a checkpoint for the failed draft,
  // or both a checkpoint and an idle save for a newer, unattempted edit.
  private exit?: "flushing" | "blocked" | "deferred";
  private active: Promise<boolean> | undefined;
  private pending: { text: string; expectedRevision: number; commandId: string; discarded?: boolean } | undefined;

  constructor(
    initialText: string,
    revision: number,
    write: Write,
    notify: (state: SaveState) => void,
    private readonly checkReceipt: CheckReceipt,
    delayMs = 650,
    private readonly checkpoint?: Checkpoint,
  ) {
    this.saved = this.draft = initialText;
    this.write = write;
    this.notify = notify;
    this.delayMs = delayMs;
    this.current = { status: "clean", revision };
  }

  get state(): SaveState {
    return this.current;
  }

  change(text: string): void {
    if (this.disposed || text === this.draft) return;
    this.draft = text;
    this.checkpoint?.notify(this.hasCheckpoint ? { length: text.length } : null);
    this.schedule();
  }

  setComposing(flag: boolean): void {
    if (this.disposed || flag === this.composing) return;
    this.composing = flag;
    this.schedule();
  }

  private get hasCheckpoint() {
    return typeof this.buffer === "object" && this.buffer.text === this.draft;
  }

  private schedule(): void {
    clearTimeout(this.timer);
    if (this.active || this.exit) return;
    const unchanged = this.draft === this.saved && this.buffer === "none";
    if (this.composing || unchanged || this.hasCheckpoint) this.stopStaging();
    else this.queueStage();
    // Starting or cancelling composition is not permission to retry a failed
    // save. Resume the checkpoint if needed and wait for actual new text.
    if (this.manualRetry && (this.composing || this.manualRetry.text === this.draft || this.pending?.text === this.draft)) {
      if (this.current.status !== "error") {
        this.publish({ status: "error", revision: this.current.revision, error: this.manualRetry.error });
      }
      return;
    }
    if (!this.pending) {
      const status = unchanged ? "clean" : "dirty";
      if (status !== this.current.status) this.publish({ status, revision: this.current.revision });
    }
    if (!this.composing && this.current.status !== "clean") this.queueIdleSave();
  }

  private queueIdleSave() {
    this.timer = setTimeout(() => void this.flush(), this.delayMs);
  }

  private stopStaging() {
    clearTimeout(this.stageTimer);
    this.stageTimer = undefined;
  }

  // Unlike the idle save, keep a bounded cadence under continuous input.
  // Never capture the intermediate text owned by an IME.
  private queueStage() {
    if (!this.checkpoint || this.disposed || this.composing || this.active || this.pending || this.exit ||
        this.stageTimer || this.staging || this.hasCheckpoint || (this.draft === this.saved && this.buffer === "none")) return;
    this.stageTimer = setTimeout(() => {
      this.stageTimer = undefined;
      if (!this.active && !this.pending && !this.composing && !this.disposed) void this.stage();
    }, 180);
  }

  private async writeCheckpoint(text: string, revision: number) {
    // Tauri serializes the Rust unit result as null. Local adapters can return
    // undefined. A different payload cannot confirm that the slot was changed.
    const reply: unknown = await this.checkpoint!.write(text, revision, crypto.randomUUID());
    if (reply !== null && reply !== undefined) throw new Error("MIGRATION_COMMIT_UNKNOWN");
  }

  private stage(): Promise<boolean> {
    if (this.staging) return this.staging;
    const checkpoint = this.checkpoint!;
    const text = this.draft;
    const dirty = text !== this.saved;
    const revision = this.current.revision;
    // Even a lost response can mean there is now a real on-disk checkpoint.
    this.buffer = "possible";
    this.staging = this.writeCheckpoint(text, revision).then(
      () => {
        this.buffer = dirty ? { text } : "none";
        if (!this.disposed && this.draft === text) {
          checkpoint.notify(dirty ? { length: text.length } : null);
          if (!dirty) this.publish({ status: "clean", revision });
        }
        return true;
      },
      (error: unknown) => {
        const message = error instanceof Error ? error.message : String(error);
        if (!this.disposed) checkpoint.notify({ error: message });
        if (!dirty && text === this.draft) this.publish({ status: "error", revision, error: message });
        return false;
      },
    ).finally(() => {
      this.staging = undefined;
      if (this.draft !== text) this.queueStage();
    });
    return this.staging;
  }

  get awaitingExitDecision(): boolean {
    return this.exit !== undefined && this.exit !== "flushing";
  }

  /** A retry consumes any deferred work. A second rejection needs its own decision. */
  async flushForExit(): Promise<boolean> {
    if (this.disposed || this.composing) return false;
    this.exit = "flushing";
    const saved = await this.flush();
    if (saved || this.disposed || this.current.status !== "error") this.exit = undefined;
    else if (this.exit === "flushing") this.exit = "blocked";
    return saved;
  }

  cancelExit(): void {
    if (!this.awaitingExitDecision) return;
    const resume = this.exit;
    this.exit = undefined;
    if (resume === "deferred") this.resumeAfterRejection();
  }

  // A manual save, navigation or close can cancel the normal checkpoint.
  // Only an edit that has not yet been attempted can resume idle saving.
  private resumeAfterRejection() {
    if (this.disposed || this.composing || this.pending) return;
    this.queueStage();
    if (this.manualRetry?.text !== this.draft) this.queueIdleSave();
  }

  /** False means keep the editor open, including while an IME owns uncommitted text. */
  async flush(): Promise<boolean> {
    while (!this.disposed && !this.composing && !this.awaitingExitDecision) {
      clearTimeout(this.timer);
      this.stopStaging();
      if (this.staging) {
        const ok = await this.staging;
        if (!ok && this.draft === this.saved && this.current.status === 'error') return false;
        continue;
      }
      if (!this.active && !this.pending && this.draft === this.saved) {
        if (this.buffer === "none") return true;
        // Undo back to disk text must retire an earlier dirty checkpoint.
        if (!await this.stage()) return false;
        continue;
      }
      if (!(await (this.active ?? this.startWrite()))) return false;
    }
    return false;
  }

  private async send() {
    // Retrying identical text can reuse its idempotency key. Once the author has
    // changed or undone it, resolve the receipt without ever writing that old draft.
    const command = this.pending ??= {
      text: this.draft, expectedRevision: this.current.revision, commandId: crypto.randomUUID(),
    };
    if (command.text !== this.draft) {
      const committed = await this.checkReceipt(command.text, command.expectedRevision, command.commandId, this.saved);
      if (typeof committed !== "boolean") throw new Error("MIGRATION_COMMIT_UNKNOWN");
      return committed
        ? { text: command.text, revision: command.expectedRevision + 1 }
        : { text: this.saved, revision: command.expectedRevision };
    }
    const revision = await this.write(command.text, command.expectedRevision, command.commandId);
    // A chapter.save receipt seals exactly one revision. Do not retire the
    // request or let the window close on a missing or malformed IPC reply.
    if (!Number.isSafeInteger(revision) || revision !== command.expectedRevision + 1) {
      throw new Error("MIGRATION_COMMIT_UNKNOWN");
    }
    return { text: command.text, revision };
  }

  private startWrite(): Promise<boolean> {
    const replay = this.pending !== undefined;
    this.active = this.send().then(
      ({ text, revision }) => {
        this.active = undefined;
        this.pending = undefined;
        this.manualRetry = undefined;
        this.saved = text;
        if (revision !== this.current.revision) {
          this.buffer = "none";
          if (!this.disposed) this.checkpoint?.notify(null);
        }
        this.publish({ status: this.draft === text && this.buffer === "none" ? "clean" : "dirty", revision });
        return true;
      },
      (error: unknown) => {
        this.active = undefined;
        const message = error instanceof Error ? error.message : String(error);
        // save.rs reports commit or post-commit failures as MIGRATION_COMMIT_UNKNOWN.
        // A failed retry cannot tell us whether an earlier attempt committed.
        const failed = this.pending;
        const rejected = !replay && (message === "PROJECT_BUSY" || message === "MIGRATION_SQL_FAILED");
        this.manualRetry = { text: rejected && failed ? failed.text : this.draft, error: message };
        if (rejected) {
          this.pending = undefined;
          if (this.draft === this.saved && this.buffer === "none") {
            this.publish({ status: "clean", revision: this.current.revision });
            return true;
          }
          if (failed && !failed.discarded && !this.disposed) {
            if (this.exit === "flushing") this.exit = "deferred";
            else this.resumeAfterRejection();
          }
        } else if (typeof this.buffer === "object") {
          // A committed write retires the checkpoint atomically. Without a
          // valid reply we cannot promise the previous recovery slot remains.
          this.buffer = "possible";
          if (!this.disposed) this.checkpoint?.notify(null);
        }
        this.publish({ status: "error", revision: this.current.revision, error: message });
        return false;
      },
    );
    this.publish({ status: "saving", revision: this.current.revision });
    return this.active;
  }

  private publish(state: SaveState): void {
    if (this.disposed) return;
    if (state.status === "clean") this.manualRetry = undefined;
    this.current = state;
    this.notify(state);
  }

  /** The author explicitly discarded this editor. Reverting the checkpoint
   * to the exact saved baseline can only retire an available buffer; it
   * never writes the manuscript. A locked disk may keep the previous copy. */
  async abandon(): Promise<boolean> {
    if (this.awaitingExitDecision) this.exit = "blocked";
    if (this.pending) this.pending.discarded = true;
    clearTimeout(this.timer);
    this.stopStaging();
    if (this.staging) await this.staging;
    this.stopStaging();
    if (this.buffer === "none" || !this.checkpoint) return true;
    try {
      await this.writeCheckpoint(this.saved, this.current.revision);
      this.buffer = "none";
      if (!this.disposed) this.checkpoint.notify(null);
      return true;
    } catch {
      return false;
    }
  }

  dispose(): void {
    this.disposed = true;
    clearTimeout(this.timer);
    this.stopStaging();
  }
}
