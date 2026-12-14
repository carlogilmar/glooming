<script lang="ts">
  // The band says the project is being read — only when it takes long enough
  // to notice (~300ms), because a flash of status on a small project is noise —
  // and says what a refresh re-read, for a moment. No modal, no spinner over the
  // work: a tool opened fifty times a day must not hold you at the door.
  import { untrack } from "svelte";
  import { model } from "$lib/stores/model.svelte";

  // The band remounts with each gloom; a note from before that is old news.
  const seen = untrack(() => model.noteN);
  let slow = $state(false);
  let shown = $state(false);

  // Reads `model.reading`, writes `slow`.
  $effect(() => {
    if (!model.reading) {
      slow = false;
      return;
    }
    const t = setTimeout(() => (slow = true), 300);
    return () => clearTimeout(t);
  });

  // Reads `model.noteN`, writes `shown` — a note stays up for a while, then fades.
  $effect(() => {
    if (model.noteN <= seen) return;
    shown = true;
    const t = setTimeout(() => (shown = false), 2600);
    return () => clearTimeout(t);
  });
</script>

{#if model.reading && slow}
  <span class="status" role="status">
    <i class="busy"></i>Reading the project{model.total ? ` · ${model.done} of ${model.total} files` : "…"}
  </span>
{:else if model.note && model.noteN > seen}
  <span class="status" class:gone={!shown} role="status"><i></i>{model.note}</span>
{/if}

<style>
  .status {
    display: flex;
    align-items: center;
    gap: 7px;
    margin-right: 14px;
    font-size: 11px;
    color: var(--gloom-dim);
    white-space: nowrap;
    opacity: 1;
    transition: opacity 0.6s ease;
  }
  .status.gone {
    opacity: 0;
  }
  i {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--gloom);
    flex: none;
  }
  i.busy {
    background: var(--gloom-dim);
    animation: busy var(--slow) ease-in-out infinite;
  }
  @keyframes busy {
    50% {
      opacity: 0.25;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    i.busy {
      animation: none;
    }
  }
</style>
