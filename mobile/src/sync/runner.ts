// When syncs run (design D5, "Run lifecycle"): one at a time on this phone, again when something
// changed meanwhile, with growing waits after a network failure.
import { DropboxError, isKind } from "../dropbox/errors";
import type { Db, Vault } from "../store/db";
import { PhoneFull, type SyncEngine } from "./engine";

export type Phase = "idle" | "syncing" | "downloading";

export interface SyncState {
  phase: Phase;
  /** The last attempt could not reach Dropbox. */
  offline: boolean;
  needsLogin: boolean;
  /** Why the last sync of a vault failed, in words for the user. */
  errors: Record<string, string>;
}

export interface Clock {
  set(fn: () => void, ms: number): unknown;
  clear(id: unknown): void;
}

type Lock = <T>(body: () => Promise<T>) => Promise<T>;

const EVERY = 60_000;
const AFTER_EDIT = 3_000;
const MAX_WAIT = 60_000;

export const webLock: Lock = (body) => (navigator.locks ? (navigator.locks.request("om-sync", body) as ReturnType<typeof body>) : body());

export class SyncRunner {
  private wanted = false;
  private running: Promise<void> | null = null;
  private timer: unknown = null;
  private failures = 0;
  private active = false;
  private retry = false;
  private halting = false;
  state: SyncState = { phase: "idle", offline: false, needsLogin: false, errors: {} };

  constructor(
    private readonly db: Db,
    private readonly engine: SyncEngine,
    private readonly onState: (s: SyncState) => void = () => {},
    private readonly clock: Clock = { set: (f, ms) => setTimeout(f, ms), clear: (id) => clearTimeout(id as number) },
    private readonly lock: Lock = webLock,
    private readonly online: () => boolean = () => navigator.onLine !== false,
  ) {}

  /** On screen: sync now and every minute. */
  start(): void {
    this.active = true;
    this.retry = true;
    void this.request();
  }

  /** Off screen or logged out: finish the current step, start nothing new. */
  stop(): void {
    this.active = false;
    this.clock.clear(this.timer);
    this.timer = null;
  }

  /** "Sync now" also gives failed files another chance. */
  syncNow(): Promise<void> {
    this.retry = true;
    this.failures = 0;
    return this.request();
  }

  /** An edit was saved: sync shortly, so that several keystrokes make one upload. */
  edited(): void {
    if (this.active) this.schedule(AFTER_EDIT);
  }

  /** Sync now, or once more after the sync that is running. */
  request(): Promise<void> {
    this.wanted = true;
    this.clock.clear(this.timer);
    this.running ??= this.loop().finally(() => (this.running = null));
    return this.running;
  }

  /** Stop the running sync at the next step, run `body` alone, then let syncs start again. */
  async alone<T>(body: () => Promise<T>): Promise<T> {
    this.halting = true;
    try {
      await this.running;
      return await this.lock(body);
    } finally {
      this.halting = false;
    }
  }

  private set(patch: Partial<SyncState>): void {
    this.state = { ...this.state, ...patch };
    this.onState(this.state);
  }

  private schedule(ms: number): void {
    this.clock.clear(this.timer);
    this.timer = this.clock.set(() => void this.request(), ms);
  }

  private async loop(): Promise<void> {
    while (this.wanted && !this.halting) {
      this.wanted = false;
      await this.lock(() => this.once()).catch(() => {});
    }
    this.set({ phase: "idle" });
    if (this.active && !this.state.needsLogin) this.schedule(this.failures ? Math.min(2 ** this.failures * 1000, MAX_WAIT) : EVERY);
  }

  private async once(): Promise<void> {
    if (!this.online()) {
      this.set({ offline: true });
      return;
    }
    this.set({ phase: "syncing" });
    const errors: Record<string, string> = {};
    const vaults = (await this.db.all<Vault>("vaults")).sort((a, b) => a.addedAt - b.addedAt);
    if (this.retry) for (const v of vaults) await this.engine.retryFailed(v.id);
    this.retry = false;
    try {
      for (const v of vaults) {
        await this.guard(v, errors, () => this.engine.pull(v.id));
        await this.guard(v, errors, () => this.engine.push(v.id));
      }
      // Edits typed during the push go first, then the downloads.
      this.set({ phase: "downloading" });
      for (const v of vaults) {
        await this.guard(v, errors, () => this.engine.fetchMissing(v.id, () => this.wanted || this.halting));
        if (!errors[v.id] && !this.wanted && !this.halting) await this.synced(v.id);
      }
      this.failures = 0;
      this.set({ offline: false, needsLogin: false, errors });
    } catch (e) {
      if (isKind(e, "auth")) this.set({ needsLogin: true, offline: false, errors });
      else if (isKind(e, "network")) {
        this.failures++;
        this.set({ offline: true, errors });
      } else {
        this.failures++;
        this.set({ errors: { ...errors, "": e instanceof Error ? e.message : "The sync failed" } });
      }
    }
  }

  /** A failure of one vault does not stop the others; no connection or no login stops the run. */
  private async guard(v: Vault, errors: Record<string, string>, step: () => Promise<unknown>): Promise<void> {
    try {
      await step();
    } catch (e) {
      if (isKind(e, "network", "auth")) throw e;
      if (e instanceof DropboxError || e instanceof PhoneFull) errors[v.id] ??= e.message;
      else throw e;
    }
  }

  private async synced(id: string): Promise<void> {
    await this.db.tx(["vaults"], "readwrite", async (t) => {
      const v = await t.get<Vault>("vaults", id);
      if (v) await t.put("vaults", { ...v, syncedAt: Date.now() });
    });
  }
}
