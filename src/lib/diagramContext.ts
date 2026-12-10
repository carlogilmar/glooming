// What a diagram's nodes and edges need from the canvas around them.
//
// Svelte Flow renders each node and edge as its own component, so the canvas
// hands them this through context rather than threading it through node data:
// the resolver changes whenever a file loads, and putting it in `data` would
// rewrite every node — and the stored diagram — each time one did.

import { getContext, setContext } from "svelte";
import type { Resolution } from "$lib/refs";
import type { Tone } from "$lib/diagram";

export interface NodeView {
  /** What the reference says now, against the live code. */
  resolution: Resolution;
  /**
   * Null resolution has two meanings and they must not be drawn alike: the
   * module is in the project but its file is not read yet ("not read yet" is
   * not "gone"), or it is not in the project at all.
   */
  pending: boolean;
}

export interface DiagramContext {
  view(ref: string): NodeView;
  /**
   * The source of file lines `start`–`end`, as it is on disk now — what a lines
   * node shows of itself. At most `max` lines; `more` counts the rest.
   */
  excerpt(path: string, start: number, end: number, max?: number): { lines: { n: number; text: string }[]; more: number };
  /** A connection being made by clicks: the node it starts from. */
  readonly linking: string | null;
  /** Start one — the next node clicked is where the line goes. */
  startLink(id: string): void;
  /** The node under the pointer — its lines flow. */
  readonly hovered: string | null;
  /** Is this node the function the code pane has selected? */
  isCurrent(ref: string): boolean;
  setTone(id: string, tone: Tone | undefined): void;
  setText(id: string, text: string): void;
  setLabel(edgeId: string, label: string): void;
  remove(id: string): void;
  /** An edit (a caption, a label) began or ended — undo snapshots wait for it. */
  editing(on: boolean): void;
}

const KEY = Symbol("diagram");

export const provideDiagram = (ctx: DiagramContext) => setContext(KEY, ctx);
export const useDiagram = () => getContext<DiagramContext>(KEY);
