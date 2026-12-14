// The project model's state, as the UI needs it: is the project being read, how
// far along, and which generation of it answers queries now.
//
// The model lives in Rust (IMPLEMENTATION_PLAN.md §12). Building and refreshing
// return at once and report through events, so opening a project never waits:
// the Hub, the code and the Woop work immediately — only queries wait, and they
// rerun by themselves when `generation` moves.

import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import * as ipc from "$lib/ipc";

interface Progress {
  path: string;
  done: number;
  total: number;
  generation: number;
}
interface Ready {
  path: string;
  files: number;
  lines: number;
  ms: number;
  partial: number;
  skipped: number;
  generation: number;
}
interface Changed {
  path: string;
  reread: string[];
  added: string[];
  removed: string[];
  files: number;
  lines: number;
  generation: number;
}

class ModelStore {
  /** The project being modelled. */
  path = $state<string | null>(null);
  /** Reading the whole project, the first time. */
  reading = $state(false);
  done = $state(0);
  total = $state(0);
  files = $state(0);
  lines = $state(0);
  /** What answers queries now. 0 until the first build lands. */
  generation = $state(0);
  /** A one-line account of the last thing that happened, for the band. */
  note = $state("");
  /** Bumped with each note, so the band can show it again. */
  noteN = $state(0);
  private started = 0;
  private unlisten: UnlistenFn[] = [];

  private say(note: string) {
    this.note = note;
    this.noteN += 1;
  }

  private async wire() {
    if (this.unlisten.length) return;
    this.unlisten = await Promise.all([
      listen<Progress>("model://progress", ({ payload: p }) => {
        if (p.path !== this.path) return;
        this.done = p.done;
        this.total = p.total;
      }),
      listen<Ready>("model://ready", ({ payload: r }) => {
        if (r.path !== this.path) return;
        this.reading = false;
        this.files = r.files;
        this.lines = r.lines;
        this.generation = r.generation;
        // Said only when reading took long enough to have been seen.
        if (performance.now() - this.started > 300) {
          const extra = [r.partial && `${r.partial} partly read`, r.skipped && `${r.skipped} skipped`].filter(Boolean);
          this.say(`${r.files} files · read${extra.length ? " · " + extra.join(" · ") : ""}`);
        }
      }),
      listen<Changed>("model://changed", ({ payload: c }) => {
        if (c.path !== this.path) return;
        this.files = c.files;
        this.lines = c.lines;
        this.generation = c.generation;
        const n = c.reread.length + c.added.length + c.removed.length;
        this.say(n === 1 ? `re-read ${c.reread[0] ?? c.added[0] ?? c.removed[0]}` : `re-read ${n} files`);
      }),
    ]);
  }

  /** A project was opened: read all of it, in the background. */
  async open(path: string) {
    await this.wire();
    this.path = path;
    this.reading = true;
    this.done = 0;
    this.total = 0;
    this.generation = 0;
    this.note = "";
    this.started = performance.now();
    await ipc.modelBuild(path).catch(() => (this.reading = false));
  }

  /** The window came back: re-read what changed. */
  async refresh() {
    if (!this.path || this.reading) return;
    await ipc.modelRefresh(this.path).catch(() => {});
  }

  close() {
    this.path = null;
    this.reading = false;
    this.generation = 0;
    this.note = "";
  }
}

export const model = new ModelStore();
