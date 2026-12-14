<script lang="ts">
  // ⌘N / + New Gloom — the name, and nothing else.
  //
  // A gloom used to start unnamed, with its name selected in the band, so
  // skipping it cost one key. In use, skipping is what happened: the Hub filled
  // with "Unnamed gloom", an index entry that says nothing. Nothing is created
  // until there is a name, so cancelling leaves nothing behind.
  //
  // It asked the TYPE too — text or diagram, two cards with a picture each — and
  // that was cut once a note could hold diagrams (and queries) among its prose:
  // a gloom is a note, and what goes in it is decided while writing it, not
  // before. Diagram glooms made before that still open as they were.
  //
  // Started from a selection (*Write about this* / *Draw this* in the code pane)
  // it is `seed`ed: the first reference is already in it — as a line of the
  // note, or as the first node of a diagram in it — so the only question left is
  // the name, and a suggestion from the reference is taken if you press ↵.
  import type { GloomKind } from "$lib/ipc";

  let {
    oncreate,
    onclose,
    seed = null,
  }: {
    oncreate: (title: string) => Promise<void> | void;
    onclose: () => void;
    seed?: { ref: string; label: string; kind: GloomKind } | null;
  } = $props();

  let title = $state("");
  let busy = $state(false);
  let input = $state<HTMLInputElement | null>(null);
  /** From a selection, a name to accept with ↵: `How Billing.charge works`. */
  const suggestion = $derived(seed ? `How ${seed.label.split(":")[0]} works` : "");
  const name = $derived(title.trim() || suggestion);
  const ok = $derived(name.length > 0);

  $effect(() => {
    input?.focus();
  });

  async function submit() {
    if (!ok || busy) return;
    busy = true;
    try {
      await oncreate(name);
    } finally {
      busy = false;
    }
  }
</script>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" onclick={onclose}>
  <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
  <form
    class="panel"
    onclick={(e) => e.stopPropagation()}
    onsubmit={(e) => {
      e.preventDefault();
      void submit();
    }}
  >
    <b class="kicker">New gloom</b>
    <label for="gloom-name">What are you trying to understand?</label>
    <input
      id="gloom-name"
      bind:this={input}
      bind:value={title}
      spellcheck="false"
      autocomplete="off"
      placeholder={suggestion || "How an invoice gets charged"}
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.preventDefault();
          onclose();
        }
        // The shell's window keys must not see what is typed here.
        e.stopPropagation();
      }}
    />

    {#if seed}
      <p class="seed">
        Starting with <code>{seed.label}</code>{seed.kind === "diagram" ? " in a diagram" : ""}
      </p>
    {/if}

    <div class="row">
      <span class="keys">↵ create · esc cancel</span>
      <button type="button" class="cancel" onclick={onclose}>Cancel</button>
      <button type="submit" class="go" disabled={!ok || busy}>Create gloom</button>
    </div>
  </form>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 24;
    background: rgba(10, 12, 16, 0.4);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 14vh;
  }
  .panel {
    width: min(500px, 94vw);
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 18px 20px 16px;
    background: var(--gloom-bg);
    border: 1px solid color-mix(in srgb, var(--gloom) 30%, transparent);
    border-radius: 10px;
    box-shadow: 0 24px 70px rgba(10, 12, 16, 0.35);
  }
  .kicker {
    font-family: var(--display);
    font-size: 11.5px;
    font-weight: 600;
    letter-spacing: 0.28em;
    text-transform: uppercase;
    color: var(--gloom-new);
  }
  label {
    font-size: 13px;
    color: var(--gloom-dim);
  }
  /* The name is set as it will appear in the band: serif, near-white on ink,
     with the rule under it that says the line is live. */
  input {
    font-family: var(--serif);
    font-size: 19px;
    color: var(--gloom-ink);
    background: transparent;
    border: 0;
    border-bottom: 1.5px solid var(--gloom);
    padding: 4px 0 6px;
    outline: none;
  }
  input::placeholder {
    color: color-mix(in srgb, var(--gloom-dim) 60%, transparent);
    font-style: italic;
  }
  .seed {
    margin: 10px 0 4px;
    font-size: 12px;
    color: var(--gloom-dim);
  }
  .seed code {
    font: 11.5px var(--mono);
    color: var(--gloom-ink);
    background: color-mix(in srgb, var(--gloom-ink) 8%, transparent);
    padding: 1px 6px;
    border-radius: 4px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .keys {
    flex: 1;
    font-family: var(--mono);
    font-size: 10px;
    color: var(--gloom-dim);
  }
  .cancel,
  .go {
    font: inherit;
    font-size: 12px;
    font-weight: 600;
    padding: 4px 12px;
    border-radius: 5px;
    cursor: pointer;
  }
  .cancel {
    color: var(--gloom-dim);
    background: transparent;
    border: 1px solid color-mix(in srgb, white 16%, transparent);
  }
  .go {
    color: var(--gloom-bg);
    background: var(--gloom-new);
    border: 1px solid var(--gloom-new);
  }
  .go:disabled {
    opacity: 0.4;
    cursor: default;
  }
</style>
