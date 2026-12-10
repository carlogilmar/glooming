<script lang="ts">
  // What goes on the canvas: a module, a function, or a note — the ⌘T palette,
  // shrunk to where you double-clicked.
  //
  // Functions are known only for files already read, so the module under the
  // highlight is read on the way past (`onactive`): type `Billing`, and its
  // functions arrive under it a moment later. Inserted the way `/` inserts in
  // prose — the full module name, no arity — so a node means every arity until
  // you narrow it.
  import type { PickEntry as Entry } from "$lib/diagram";
  import { looksLikeRef } from "$lib/refs";

  let {
    x,
    y,
    entries,
    from = null,
    onpick,
    onactive,
    onclose,
  }: {
    x: number;
    y: number;
    entries: Entry[];
    /** Set when the node will be connected below another — notes cannot be. */
    from?: string | null;
    onpick: (e: Entry) => void;
    onactive?: (e: Entry) => void;
    onclose: () => void;
  } = $props();

  let query = $state("");
  let active = $state(0);
  let input = $state<HTMLInputElement | null>(null);

  function fuzzy(q: string, s: string) {
    let i = 0;
    for (const c of s) if (c === q[i]) i++;
    return i === q.length;
  }

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    let list = entries;
    if (q) {
      const sub = list.filter((e) => e.value.toLowerCase().includes(q));
      const fz = list.filter((e) => !sub.includes(e) && fuzzy(q, e.value.toLowerCase()));
      list = [...sub, ...fz];
    }
    list = list.slice(0, 8);
    // A full reference typed out — `IC.Pipeline.handle_message/3:5` — is used as
    // written, first, when the list does not already hold exactly it. The node
    // resolves it live like any other, so a typo shows as struck through rather
    // than being silently corrected.
    const typed = query.trim();
    if (typed.includes(".") && looksLikeRef(typed) && !list.some((e) => e.value === typed)) {
      const kind = /^[A-Z][A-Za-z0-9_]*(?:\.[A-Z][A-Za-z0-9_]*)*$/.test(typed) ? "mod" : "fn";
      list = [{ kind, value: typed, typed: true }, ...list.slice(0, 7)];
    }
    // A note is offered only where it can go: not at the end of a connection.
    if (query.trim() && !from) list = [...list, { kind: "note", value: query.trim() }];
    return list;
  });

  $effect(() => {
    input?.focus();
  });

  // Read the highlighted module's file, so its functions can be offered.
  // Reads `shown` and `active`, writes nothing of its own.
  $effect(() => {
    const e = shown[Math.min(active, shown.length - 1)];
    if (e?.kind === "mod") onactive?.(e);
  });

  function split(v: string, kind: Entry["kind"]) {
    const parts = v.split(".");
    const tail = kind === "fn" ? parts.slice(-2).join(".") : parts[parts.length - 1];
    return { head: v.slice(0, v.length - tail.length), tail };
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="picker nodrag nopan nowheel"
  style:left="{x}px"
  style:top="{y}px"
  onpointerdown={(e) => e.stopPropagation()}
>
  <input
    bind:this={input}
    bind:value={query}
    oninput={() => (active = 0)}
    placeholder={from ? "A module or a function…" : "A module, a function — or a note"}
    spellcheck="false"
    onkeydown={(e) => {
      e.stopPropagation();
      if (e.key === "ArrowDown") {
        e.preventDefault();
        active = Math.min(shown.length - 1, active + 1);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        active = Math.max(0, active - 1);
      } else if (e.key === "Enter") {
        e.preventDefault();
        const pick = shown[active];
        if (pick) onpick(pick);
      } else if (e.key === "Escape") {
        e.preventDefault();
        onclose();
      }
    }}
    onblur={() => setTimeout(onclose, 120)}
  />
  <div class="list">
    {#each shown as e, i (e.kind + e.value)}
      {@const s = split(e.value, e.kind)}
      <button
        class="it {e.kind}"
        class:on={i === active}
        onmousedown={(ev) => ev.preventDefault()}
        onmouseenter={() => (active = i)}
        onclick={() => onpick(e)}
      >
        <span class="ty">{e.kind === "mod" ? "mod" : e.kind === "note" ? "note" : e.priv ? "defp" : "def"}</span>
        {#if e.kind === "note"}
          <span>“{e.value}”</span>
        {:else if e.typed}
          <span>{e.value} <span class="dim">— as written</span></span>
        {:else}
          <span><span class="dim">{s.head}</span>{s.tail}</span>
        {/if}
      </button>
    {:else}
      <div class="none">nothing in the project matches</div>
    {/each}
  </div>
  {#if from}<div class="from">connected below {from}</div>{/if}
</div>

<style>
  .picker {
    position: absolute;
    z-index: 10;
    width: 320px;
    background: var(--bg-raised);
    border: 1px solid var(--line);
    border-radius: 8px;
    box-shadow: 0 8px 24px color-mix(in srgb, var(--fg) 14%, transparent);
    overflow: hidden;
  }
  input {
    width: 100%;
    box-sizing: border-box;
    border: 0;
    border-bottom: 1px solid var(--line-soft);
    background: transparent;
    padding: 8px 10px;
    font: 12px var(--mono);
    color: var(--fg);
    outline: none;
  }
  .list {
    max-height: 260px;
    overflow: auto;
  }
  .it {
    display: flex;
    width: 100%;
    gap: 8px;
    align-items: baseline;
    padding: 4px 10px;
    border: 0;
    background: transparent;
    text-align: left;
    font: 11.5px var(--mono);
    color: var(--fg);
    cursor: pointer;
  }
  .it.on {
    background: color-mix(in srgb, var(--accent) 10%, transparent);
  }
  .ty {
    flex: none;
    width: 30px;
    font: 600 9px var(--sans);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--fg-faint);
  }
  .mod .ty {
    color: var(--gloom-deep);
  }
  .note .ty {
    color: var(--read);
  }
  .note {
    font-family: var(--serif);
    font-style: italic;
  }
  .dim {
    color: var(--fg-faint);
  }
  .none {
    padding: 6px 10px;
    font-size: 11px;
    color: var(--fg-faint);
  }
  .from {
    padding: 5px 10px;
    font-size: 10px;
    color: var(--fg-faint);
    border-top: 1px solid var(--line-soft);
  }
</style>
