export interface SaveState {
  status: "clean" | "dirty" | "saving" | "error";
  revision: number;
  error?: string;
}

type Write = (text: string, expectedRevision: number, commandId: string) => Promise<number>;
type CheckReceipt = (text: string, expectedRevision: number, commandId: string, previous: string) => Promise<boolean>;

/** One coordinator per open document. Flush before switching documents or disposing. */
export class Autosave {
  private saved: string;
  private draft: string;
  private readonly write: Write;
  private readonly notify: (state: SaveState) => void;
  private readonly delayMs: number;
  private current: SaveState;
  private timer?: ReturnType<typeof setTimeout>;
  private composing = false;
  private disposed = false;
  private active: Promise<boolean> | undefined;
  private pending: { text: string; expectedRevision: number; commandId: string } | undefined;

  constructor(
    initialText: string,
    revision: number,
    write: Write,
    notify: (state: SaveState) => void,
    private readonly checkReceipt: CheckReceipt,
    delayMs = 650,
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
    this.schedule();
  }

  setComposing(flag: boolean): void {
    if (this.disposed || flag === this.composing) return;
    this.composing = flag;
    this.schedule();
  }

  private schedule(): void {
    clearTimeout(this.timer);
    if (this.active) return;
    if (!this.pending) {
      const status = this.draft === this.saved ? "clean" : "dirty";
      if (status !== this.current.status) this.publish({ status, revision: this.current.revision });
    }
    if (!this.composing && this.current.status !== "clean") {
      this.timer = setTimeout(() => void this.flush(), this.delayMs);
    }
  }

  /** False means keep the editor open, including while an IME owns uncommitted text. */
  async flush(): Promise<boolean> {
    while (!this.disposed && !this.composing) {
      clearTimeout(this.timer);
      if (!this.active && !this.pending && this.draft === this.saved) return true;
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
      return committed
        ? { text: command.text, revision: command.expectedRevision + 1 }
        : { text: this.saved, revision: command.expectedRevision };
    }
    const revision = await this.write(command.text, command.expectedRevision, command.commandId);
    return { text: command.text, revision };
  }

  private startWrite(): Promise<boolean> {
    const replay = this.pending !== undefined;
    this.active = this.send().then(
      ({ text, revision }) => {
        this.active = undefined;
        this.pending = undefined;
        this.saved = text;
        this.publish({ status: this.draft === text ? "clean" : "dirty", revision });
        return true;
      },
      (error: unknown) => {
        this.active = undefined;
        const message = error instanceof Error ? error.message : String(error);
        // save.rs reports commit or post-commit failures as MIGRATION_COMMIT_UNKNOWN.
        // A failed retry cannot tell us whether an earlier attempt committed.
        if (!replay && (message === "PROJECT_BUSY" || message === "MIGRATION_SQL_FAILED")) {
          this.pending = undefined;
          if (this.draft === this.saved) {
            this.publish({ status: "clean", revision: this.current.revision });
            return true;
          }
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

  dispose(): void {
    this.disposed = true;
    clearTimeout(this.timer);
  }
}
