<script lang="ts">
  // ⌘N / + New Gloom — the name first, then what kind of gloom it is.
  //
  // A gloom used to start unnamed, with its name selected in the band, so
  // skipping it cost one key. In use, skipping is what happened: the Hub filled
  // with "Unnamed gloom", an index entry that says nothing. Nothing is created
  // until there is a name, so cancelling leaves nothing behind.
  //
  // The type — text or diagram — is asked here too, and made cheap rather than
  // removed (`mockup/diagrams.html`): the name stays the first thing and the real
  // decision; the type you used last is preselected, so the common case is still
  // name, ↵; ↑/↓ switch it without leaving the field; the button says what it
  // will make. And while a gloom is still empty it offers the other type, so a
  // wrong pick here costs one click later.
  //
  // Started from a selection (*Write about this* / *Draw this* in the code pane)
  // it is `seed`ed: the action already picked the type and the first reference
  // is already in it, so the only question left is the name — and a suggestion
  // from the reference is offered, taken if you just press ↵.
  import type { GloomKind } from "$lib/ipc";

  let {
    oncreate,
    onclose,
    seed = null,
  }: {
    oncreate: (title: string, kind: GloomKind) => Promise<void> | void;
    onclose: () => void;
    seed?: { ref: string; label: string; kind: GloomKind } | null;
  } = $props();

  const KEY = "gloomKind";
  function lastKind(): GloomKind {
    try {
      return localStorage.getItem(KEY) === "diagram" ? "diagram" : "text";
    } catch {
      return "text";
    }
  }

  let title = $state("");
  let busy = $state(false);
  let input = $state<HTMLInputElement | null>(null);
  const last = lastKind();
  // svelte-ignore state_referenced_locally
  let kind = $state<GloomKind>(seed?.kind ?? last);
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
      try {
        localStorage.setItem(KEY, kind);
      } catch {
        /* remembered next time if storage comes back */
      }
      await oncreate(name, kind);
    } finally {
      busy = false;
    }
  }

  function pick(k: GloomKind) {
    kind = k;
    input?.focus();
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
        // The name is one line, so ↑/↓ are free: they choose the type
        // without leaving the field.
        if (!seed && (e.key === "ArrowUp" || e.key === "ArrowDown")) {
          e.preventDefault();
          kind = kind === "text" ? "diagram" : "text";
        }
        // The shell's window keys must not see what is typed here.
        e.stopPropagation();
      }}
    />

    {#if seed}
      <p class="seed">
        A {seed.kind === "diagram" ? "diagram" : "text gloom"}, starting with <code>{seed.label}</code>
      </p>
    {:else}
    <div class="kinds" role="radiogroup" aria-label="What kind of gloom">
      <button
        type="button"
        role="radio"
        aria-checked={kind === "text"}
        class="kind"
        class:on={kind === "text"}
        onclick={() => pick("text")}
        ondblclick={() => void submit()}
      >
        <!-- The picture is what you will get, not an icon for it. -->
        <span class="pic" aria-hidden="true">
          <svg viewBox="0 0 200 64">
            <g stroke="var(--gloom-dim)" stroke-width="3" stroke-linecap="round" opacity="0.7">
              <line x1="22" y1="16" x2="150" y2="16" /><line x1="22" y1="28" x2="60" y2="28" />
              <line x1="112" y1="28" x2="170" y2="28" /><line x1="22" y1="40" x2="134" y2="40" />
              <line x1="22" y1="52" x2="96" y2="52" />
            </g>
            <rect x="64" y="23" width="44" height="10" rx="3" fill="var(--gloom)" opacity="0.85" />
          </svg>
        </span>
        <b>Text</b>
        <span class="d">Write what you find. ▷ Gloom walks the code in the order you wrote it.</span>
        {#if last === "text"}<span class="last">last used</span>{/if}
      </button>
      <button
        type="button"
        role="radio"
        aria-checked={kind === "diagram"}
        class="kind"
        class:on={kind === "diagram"}
        onclick={() => pick("diagram")}
        ondblclick={() => void submit()}
      >
        <span class="pic" aria-hidden="true">
          <svg viewBox="0 0 200 64">
            <g fill="none" stroke="var(--gloom-dim)" stroke-width="1.6">
              <path d="M100 19 C100 28 60 28 60 37" /><path d="M100 19 C100 28 140 28 140 37" />
            </g>
            <rect x="76" y="7" width="48" height="12" rx="3" fill="none" stroke="var(--gloom)" stroke-width="1.6" />
            <rect x="36" y="37" width="48" height="12" rx="3" fill="none" stroke="var(--gloom-dim)" stroke-width="1.6" />
            <rect x="116" y="37" width="48" height="12" rx="3" fill="var(--gloom)" opacity="0.85" />
            <rect x="166" y="8" width="26" height="16" rx="1" fill="var(--gloom-dim)" opacity="0.35" />
          </svg>
        </span>
        <b>Diagram</b>
        <span class="d">Place the code you find and connect it. Every node opens its code.</span>
        {#if last === "diagram"}<span class="last">last used</span>{/if}
      </button>
    </div>
    {/if}

    <div class="row">
      <span class="keys">{seed ? "↵ create · esc cancel" : "↑↓ type · ↵ create · esc cancel"}</span>
      <button type="button" class="cancel" onclick={onclose}>Cancel</button>
      <button type="submit" class="go" disabled={!ok || busy}>
        {kind === "diagram" ? "Create diagram" : "Create text gloom"}
      </button>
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
  .kinds {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    margin: 12px 0 8px;
  }
  .kind {
    position: relative;
    display: flex;
    flex-direction: column;
    text-align: left;
    font: inherit;
    color: var(--gloom-ink);
    background: color-mix(in srgb, var(--gloom-ink) 4%, transparent);
    border: 1px solid color-mix(in srgb, var(--gloom-ink) 14%, transparent);
    border-radius: 9px;
    padding: 10px 12px 11px;
    cursor: pointer;
    transition:
      border-color 0.15s ease,
      background 0.15s ease;
  }
  .kind:hover {
    border-color: color-mix(in srgb, var(--gloom-ink) 32%, transparent);
  }
  .kind.on {
    border-color: var(--gloom);
    background: color-mix(in srgb, var(--gloom) 11%, transparent);
  }
  .pic {
    display: block;
    height: 64px;
    border-radius: 6px;
    background: color-mix(in srgb, var(--gloom-ink) 6%, transparent);
    margin-bottom: 8px;
    overflow: hidden;
  }
  .pic svg {
    display: block;
    width: 100%;
    height: 100%;
  }
  .kind b {
    font-family: var(--serif);
    font-size: 15px;
    margin-bottom: 3px;
  }
  .kind .d {
    font-size: 11px;
    line-height: 1.45;
    color: var(--gloom-dim);
  }
  .last {
    position: absolute;
    top: 8px;
    right: 9px;
    font-size: 9px;
    font-weight: 600;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--gloom-dim);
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
  @media (prefers-reduced-motion: reduce) {
    .kind {
      transition: none;
    }
  }
</style>
