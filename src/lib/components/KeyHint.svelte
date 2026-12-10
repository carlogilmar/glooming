<script lang="ts">
  // The shortcut HUD: an ink capsule under the band, for about a second.
  //
  // A flash on a repeating event is a TRANSITION, never keyframes (see *Motion
  // means something*): keyframes restart from zero, so pressing ⌘2 ⌘3 ⌘2 would
  // blink three times. Here the capsule snaps on in 40ms and a slow transition
  // carries it off; a press while it is still up only swaps the words and keeps
  // it lit. Opacity only — nothing moves, so reduced motion has nothing to take.
  import { keyhint } from "$lib/stores/keyhint.svelte";

  let on = $state(false);

  // Reads the store, writes only `on` — never what it reads.
  $effect(() => {
    if (!keyhint.n) return;
    on = true;
    const off = setTimeout(() => (on = false), 950);
    return () => clearTimeout(off);
  });
</script>

{#if keyhint.n}
  <div class="hint" class:on class:muted={keyhint.muted} role="status" aria-live="polite">
    <span class="keys">
      {#each keyhint.keys as k, i (i)}<kbd>{k}</kbd>{/each}
    </span>
    <span class="label">{keyhint.label}</span>
  </div>
{/if}

<style>
  .hint {
    position: absolute;
    top: 12px;
    left: 50%;
    transform: translateX(-50%);
    z-index: 40;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 6px 14px 6px 8px;
    border-radius: 999px;
    background: var(--gloom-bg);
    color: var(--gloom-ink);
    box-shadow: 0 8px 26px rgba(10, 12, 16, 0.28);
    pointer-events: none;
    white-space: nowrap;
    opacity: 0;
    transition: opacity 0.45s ease;
  }
  .hint.on {
    opacity: 1;
    transition: opacity 0.04s ease;
  }
  .keys {
    display: flex;
    gap: 3px;
  }
  kbd {
    min-width: 20px;
    text-align: center;
    font: 600 11px var(--mono);
    color: var(--gloom-ink);
    background: color-mix(in srgb, var(--gloom-ink) 12%, transparent);
    border: 1px solid color-mix(in srgb, var(--gloom-ink) 22%, transparent);
    border-bottom-width: 2px;
    border-radius: 5px;
    padding: 1px 5px;
  }
  .label {
    font-size: 12.5px;
    font-weight: 600;
    max-width: 420px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* The key could do nothing: said, but quieter. */
  .muted .label {
    font-weight: 400;
    color: var(--gloom-dim);
  }
</style>
