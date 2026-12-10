// What a shortcut just did — said for a moment, where you can see it.
//
// A keyboard command has no button to light up, so without this a key that
// worked and a key that did nothing look the same: nothing moved where you were
// looking. The hint names the RESULT, not the key — `⌘B Files hidden`, `⌘R
// Reading off` — and a key that could do nothing says why, quieter (`⌘3 No gloom
// open`), so a dead key never reads as a broken one.
//
// For the app's commands only. Vim motions and esc fire too often to announce:
// a hint on every `j` is noise, and noise is what gets this kind of thing turned off.

class KeyHint {
  keys = $state<string[]>([]);
  label = $state("");
  /** The key did nothing, and this says why — drawn quieter. */
  muted = $state(false);
  /** Bumped on every show, so the same hint twice still re-lights. */
  n = $state(0);

  show(keys: string[], label: string, muted = false) {
    this.keys = keys;
    this.label = label;
    this.muted = muted;
    this.n += 1;
  }
}

export const keyhint = new KeyHint();
