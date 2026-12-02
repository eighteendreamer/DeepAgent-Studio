import {
  terminalSessionOpen, terminalSessionRead, terminalSessionWrite, terminalSessionResize,
  terminalSessionRenew, terminalSessionClose, terminalSessionSubscribe,
  terminalSessionWriteBytes, terminalSessionLock, terminalSessionUnlock,
  terminalSessionWatchLease, terminalSessionRelease, terminalSessionTakeover,
  type TerminalSession, type TerminalInputLease, type TerminalTarget, type TerminalInputHolder,
} from "../../api";

export type TerminalControllerState = "starting" | "running" | "exited" | "error";

interface TerminalSink {
  /** Resolve only when xterm has parsed this batch, not when it was merely queued. */
  write(text: string): Promise<void>;
  state(state: TerminalControllerState, error?: string): void;
  gap(): void;
  bytes?(data: Uint8Array, eof: boolean): Promise<void>;
  inputError?(error: unknown): void;
  control?(holder: TerminalInputHolder): void;
}

/** One mounted UI tab, one backend session, one byte cursor and one streaming decoder. */
export class TerminalSessionController {
  private current: [TerminalSession, TerminalInputLease] | null = null;
  private closing: Promise<void> | null = null;
  private disposed = false;
  private stopped = false;
  private started = false;
  private cursor = 0;
  private decoder = new TextDecoder("utf-8");
  private readTimer: ReturnType<typeof setTimeout> | null = null;
  private renewTimer: ReturnType<typeof setTimeout> | null = null;
  private unsubscribe: (() => void) | null = null;
  private unwatchLease: (() => void) | null = null;
  private lending = false;
  private loan: TerminalInputLease | null = null;
  private reading = false;
  private readRequested = false;
  private inputs: Promise<void> = Promise.resolve();
  private lastSize: { cols: number; rows: number } | null = null;
  private locked = false;
  private queuedBytes = 0;

  constructor(
    private target: TerminalTarget,
    private runId: string,
    private sink: TerminalSink,
    private cwd?: string,
  ) {}

  async open(cols: number, rows: number): Promise<void> {
    if (this.started || this.disposed) throw new Error("Terminal controller cannot be reopened");
    this.started = true;
    this.sink.state("starting");
    try {
      const current = await terminalSessionOpen(this.runId, cols, rows, this.target, this.cwd);
      this.current = current;
      if (this.disposed) {
        await this.close();
        return;
      }
      this.lastSize = { cols, rows };
      const unwatch = await terminalSessionWatchLease(current[0], lease => this.acceptLease(lease));
      if (this.disposed || this.stopped) { unwatch(); await this.close(); return; }
      this.unwatchLease = unwatch;
      const unsubscribe = await terminalSessionSubscribe(current[0], () => this.requestRead(), error => {
        if (!this.disposed) this.fail(error);
      });
      if (this.disposed || this.stopped) {
        unsubscribe();
        return;
      }
      this.unsubscribe = unsubscribe;
      this.sink.state("running");
      // Subscribe before draining: output arriving in either window must be read.
      this.requestRead();
      this.scheduleRenewal();
    } catch (error) {
      if (!this.disposed) this.fail(error);
      throw error;
    }
  }

  private requestRead() {
    if (this.disposed || this.stopped) return;
    if (this.reading) { this.readRequested = true; return; }
    if (this.readTimer === null) this.readTimer = setTimeout(() => this.read(), 0);
  }

  private async read(): Promise<void> {
    this.readTimer = null;
    const current = this.current;
    if (!current || this.disposed || this.stopped || this.reading) return;
    this.reading = true;
    this.readRequested = false;
    try {
      const chunk = await terminalSessionRead(current[0], this.cursor);
      if (this.disposed || this.stopped || this.current !== current) return;
      if (chunk.truncated) {
        this.decoder = new TextDecoder("utf-8");
        this.sink.gap();
      }
      if (this.sink.bytes) await this.sink.bytes(new Uint8Array(chunk.data), !!chunk.eof);
      else {
        const text = this.decoder.decode(new Uint8Array(chunk.data), { stream: !chunk.eof });
        if (text) await this.sink.write(text);
      }
      if (this.disposed || this.stopped || this.current !== current) return;
      this.cursor = chunk.cursor;
      if (chunk.eof) {
        this.stop();
        this.sink.state("exited");
        return;
      }
      // A capped response can leave bytes ready; keep draining after parser ACK.
      this.readRequested ||= chunk.data.length > 0;
    } catch (error) {
      if (!this.disposed) this.fail(error);
    } finally {
      this.reading = false;
      if (this.readRequested) this.requestRead();
    }
  }

  private scheduleRenewal() {
    if (this.disposed || this.stopped) return;
    // Existing production leases last 30 minutes. Renew explicitly, never take over silently.
    this.renewTimer = setTimeout(async () => {
      this.renewTimer = null;
      const current = this.current;
      if (!current || this.disposed || this.stopped) return;
      try {
        await terminalSessionRenew(...current);
        if (!this.disposed && this.current === current) this.scheduleRenewal();
      } catch (error) {
        if (!this.disposed) this.fail(error);
      }
    }, 60_000);
  }

  private enqueue(operation: (session: TerminalSession, lease: TerminalInputLease) => Promise<void>) {
    const current = this.current;
    const work = this.inputs.then(async () => {
      if (!current || this.disposed || this.stopped || this.current !== current) return;
      await operation(...current);
    });
    // Retain a settled ordering tail; the returned operation still rejects and displays its error.
    this.inputs = work.catch(() => {});
    return work.catch((error: unknown) => {
      if (!this.disposed) { if (this.sink.inputError) this.sink.inputError(error); else this.fail(error); }
      throw error;
    });
  }

  write(data: string): Promise<void> {
    if (this.current && (this.current[1].holder !== "user" || this.lending)) return Promise.reject(new Error("AI controls this terminal; take over before typing"));
    return this.enqueue((session, lease) => {
      if (this.locked) throw new Error("Terminal session is locked");
      if (lease.holder !== "user" || this.lending) throw new Error("AI controls this terminal; take over before typing");
      return terminalSessionWrite(session, lease, data);
    });
  }

  writeBytes(data: Uint8Array): Promise<void> {
    if (this.current && (this.current[1].holder !== "user" || this.lending)) return Promise.reject(new Error("AI controls this terminal; take over before typing"));
    if (data.length > 64 * 1024 || this.queuedBytes + data.length > 256 * 1024) return Promise.reject(new Error("Terminal binary input queue limit exceeded"));
    const bytes = data.slice(); this.queuedBytes += bytes.length;
    return this.enqueue((session, lease) => {
      if (this.locked) throw new Error("Terminal session is locked");
      if (lease.holder !== "user" || this.lending) throw new Error("AI controls this terminal; take over before typing");
      return terminalSessionWriteBytes(session, lease, bytes);
    }).finally(() => { this.queuedBytes -= bytes.length; });
  }
  async flushInputs(): Promise<void> { await this.inputs; }
  private acceptLease(lease: TerminalInputLease) {
    const current = this.current;
    if (!current || this.disposed || lease.sessionId !== current[0].sessionId || lease.runId !== current[0].runId || lease.epoch <= current[1].epoch) return;
    current[1] = lease;
    if (lease.holder === "user") this.loan = null;
    this.sink.control?.(lease.holder);
  }
  async lend(): Promise<{ session: TerminalSession; lease: TerminalInputLease }> {
    await this.flushInputs();
    const current = this.current;
    if (!current || this.disposed || this.stopped || this.locked) throw new Error("Terminal is unavailable");
    if (this.lending || current[1].holder !== "user") throw new Error("AI already controls this terminal");
    this.lending = true;
    try {
      const lease = await terminalSessionRelease(...current, "runtime");
      this.acceptLease(lease);
      this.loan = lease;
      return { session: { ...current[0] }, lease };
    } finally { this.lending = false; }
  }
  async returnControl(offered: TerminalInputLease): Promise<void> {
    const current = this.current;
    if (!current || this.disposed || current[1].holder !== "runtime" || this.loan?.leaseId !== offered.leaseId) return;
    this.acceptLease(await terminalSessionRelease(...current, "user"));
  }
  async takeover(): Promise<void> {
    const current = this.current;
    if (!current || this.disposed || this.locked) throw new Error("Terminal is unavailable");
    this.acceptLease(await terminalSessionTakeover(current[0], "user"));
  }
  setLock(password: string, hideOutput: boolean): Promise<void> {
    return this.enqueue(async (session, lease) => { await terminalSessionLock(session, lease, password, hideOutput); this.locked = true; });
  }
  unlock(password: string): Promise<void> {
    return this.enqueue(async (session, lease) => { await terminalSessionUnlock(session, lease, password); this.locked = false; });
  }

  resize(cols: number, rows: number): Promise<void> {
    return this.enqueue(async (session, lease) => {
      if (this.lastSize?.cols === cols && this.lastSize.rows === rows) return;
      if (this.locked) return;
      if (lease.holder !== "user") return;
      await terminalSessionResize(session, lease, cols, rows);
      this.lastSize = { cols, rows };
    });
  }

  private stop() {
    this.stopped = true;
    if (this.readTimer !== null) clearTimeout(this.readTimer);
    if (this.renewTimer !== null) clearTimeout(this.renewTimer);
    this.readTimer = this.renewTimer = null;
    this.unsubscribe?.();
    this.unsubscribe = null;
    this.unwatchLease?.();
    this.unwatchLease = null;
  }

  private fail(error: unknown) {
    this.stop();
    this.sink.state("error", error instanceof Error ? error.message : String(error));
  }

  close(): Promise<void> {
    this.disposed = true;
    this.stop();
    if (this.closing) return this.closing;
    const current = this.current;
    if (!current) return Promise.resolve();
    this.closing = terminalSessionClose(...current)
      .then(() => { this.current = null; })
      .finally(() => { this.closing = null; });
    return this.closing;
  }
}
