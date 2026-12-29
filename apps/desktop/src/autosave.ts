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
  private buffer: "none" | "possible" | "current" = "none";
  private composing = false;
  private disposed = false;
  // Resuming after a rejected exit may owe a checkpoint for the failed draft,
  // or both a checkpoint and an idle save for a newer, unattempted edit.
  private exit?: "flushing" | "blocked" | "stageOnly" | "deferred";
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
    if (this.buffer === "current") this.buffer = "possible";
    this.checkpoint?.notify(null);
    this.schedule();
  }

  setComposing(flag: boolean): void {
    if (this.disposed || flag === this.composing) return;
    this.composing = flag;
    this.schedule();
  }

  private schedule(): void {
    clearTimeout(this.timer);
    if (this.active || this.exit) return;
    if (this.composing) this.stopStaging();
    else this.queueStage();
    if (!this.pending) {
      const status = this.draft === this.saved && this.buffer === "none" ? "clean" : "dirty";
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
        this.stageTimer || this.staging || (this.draft === this.saved && this.buffer === "none")) return;
    this.stageTimer = setTimeout(() => {
      this.stageTimer = undefined;
      if (!this.active && !this.pending && !this.composing && !this.disposed) void this.stage();
    }, 180);
  }

  private stage(): Promise<boolean> {
    if (this.staging) return this.staging;
    const checkpoint = this.checkpoint!;
    const text = this.draft;
    const dirty = text !== this.saved;
    const revision = this.current.revision;
    // Even a lost response can mean there is now a real on-disk checkpoint.
    this.buffer = "possible";
    this.staging = checkpoint.write(text, revision, crypto.randomUUID()).then(
      () => {
        this.buffer = !dirty ? "none" : this.draft === text ? "current" : "possible";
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
    if ((resume === "deferred" || resume === "stageOnly") && !this.disposed && !this.composing && !this.pending) {
      this.queueStage();
      if (resume === "deferred") this.queueIdleSave();
    }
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
        if (!replay && (message === "PROJECT_BUSY" || message === "MIGRATION_SQL_FAILED")) {
          const failed = this.pending;
          this.pending = undefined;
          if (this.draft === this.saved && this.buffer === "none") {
            this.publish({ status: "clean", revision: this.current.revision });
            return true;
          }
          if (failed && !failed.discarded && !this.disposed) {
            const newer = failed.text !== this.draft;
            if (this.exit === "flushing") {
              // Close cancelled the stage timer. When the author resumes,
              // protect the current draft without retrying a rejected save.
              if (newer) this.exit = "deferred";
              else if (this.checkpoint && this.buffer !== "current") this.exit = "stageOnly";
            } else if (newer && !this.composing) {
              this.queueStage();
              this.queueIdleSave();
            }
          }
        } else if (this.buffer === "current") {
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
      await this.checkpoint.write(this.saved, this.current.revision, crypto.randomUUID());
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
