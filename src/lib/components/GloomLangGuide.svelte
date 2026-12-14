<script lang="ts">
  // The Gloom-lang guide: the recipes — a question beside the query that
  // answers it — and nothing else. A longer guide (the shape, every step,
  // depth, claims, storage) was written in the mockup and cut: too much to read;
  // the recipes were what got used, and `?` on a query lists every step.
  let { onclose }: { onclose: () => void } = $props();

  const RECIPES: [string, string][] = [
    ["What breaks if I change this?", "Billing.charge/2 |> called_by()"],
    ["How does the app reach this?", "Billing.charge/2 |> called_by(depth: 4)"],
    ["What does this job actually do?", "RenewalCron.perform/1 |> reaches(depth: 3)"],
    ["What does this module offer?", "MyApp.Billing |> functions()"],
    ["What are the background jobs?", "Oban.Worker |> used_by()"],
    ["Who implements this behaviour?", "MyApp.PaymentProvider |> used_by()"],
    ["Who talks to the database, and how much?", "MyApp.Repo |> called_by() |> modules()"],
    ["Every function following a convention", 'functions(named: "handle_*")'],
    ["Every controller", 'modules(named: "*Controller")'],
    ["Does the web layer stay out of the Repo?", "MyAppWeb |> reaches() |> within(MyApp.Repo) |> expect_none()"],
    ["Which tests call this?", "Billing.charge/2 |> unit_tests(depth: 2)"],
    ["What does no test call?", "MyApp.Billing |> untested()"],
    ["What could be private?", "MyApp.Billing |> only_called_inside()"],
    ["Where are the biggest functions?", "MyApp |> largest(5)"],
    ["Do modules call each other in a loop?", "MyApp |> cycles()"],
    ["What does a part of the app need from the rest?", "MyApp.Subscriptions |> reaches() |> outside(MyApp.Subscriptions)"],
    ["If this flow runs in production, what will I see?", "RenewalCron.perform/1 |> signals(depth: 4)"],
  ];

  const esc = (s: string) => s.replace(/[&<>"]/g, (c) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : c === ">" ? "&gt;" : "&quot;"));
  /** The editor's colours, roughly: steps in the query hue, pipes faint. */
  const paint = (q: string) =>
    esc(q)
      .replace(/\|&gt;/g, '<span class="p">|&gt;</span>')
      .replace(/\b([a-z_]+)(?=\()/g, '<span class="s">$1</span>')
      .replace(/(&quot;[^&]*&quot;)/g, '<span class="q">$1</span>');

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") {
      e.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="back" onclick={(e) => e.target === e.currentTarget && onclose()}>
  <div class="guide" role="dialog" aria-label="The Gloom-lang guide">
    <header>
      <span class="w">Gloom-lang</span><span class="s">ask your codebase</span>
      <button onclick={onclose}>esc</button>
    </header>
    <div class="body">
      <p class="lead">A thing, then steps, joined by <code>|&gt;</code>. Every query below is one you can paste into a <b>+ Woop</b>.</p>
      <table>
        <tbody>
          <tr><th>To find out</th><th>Ask</th></tr>
          {#each RECIPES as [q, a] (q)}
            <tr><td>{q}</td><td class="a">{@html paint(a)}</td></tr>
          {/each}
        </tbody>
      </table>
      <p class="keys">
        <kbd>Tab</kbd> or <kbd>↵</kbd> takes a completion · <kbd>↑</kbd><kbd>↓</kbd> move · <kbd>⌘R</kbd> runs · <kbd>esc</kbd> closes ·
        <b>?</b> on a query lists every step
      </p>
    </div>
  </div>
</div>

<style>
  .back {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: flex;
    justify-content: center;
    padding: 60px 16px;
    background: rgba(10, 14, 18, 0.42);
  }
  .guide {
    width: min(720px, 100%);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    border-radius: 12px;
    background: var(--bg);
    color: var(--fg);
    box-shadow: 0 24px 60px rgba(10, 12, 16, 0.35);
  }
  header {
    display: flex;
    align-items: baseline;
    gap: 12px;
    padding: 14px 20px;
    background: var(--gloom-bg);
    color: var(--gloom-ink);
  }
  .w {
    font-family: var(--display);
    font-size: 15px;
    font-weight: 600;
    letter-spacing: 0.26em;
    text-transform: uppercase;
    color: var(--gloom);
  }
  header .s {
    flex: 1;
    font-family: var(--serif);
    font-size: 15px;
    color: var(--gloom-dim);
  }
  header button {
    border: 1px solid color-mix(in srgb, var(--gloom-ink) 25%, transparent);
    border-radius: 6px;
    background: transparent;
    color: var(--gloom-dim);
    font-size: 11px;
    padding: 2px 8px;
    cursor: pointer;
  }
  .body {
    overflow: auto;
    padding: 8px 24px 22px;
    font-size: 13.5px;
    line-height: 1.6;
  }
  .lead {
    color: var(--fg-dim);
  }
  code {
    font: 12px var(--mono);
    padding: 1px 4px;
    border-radius: 4px;
    background: var(--bg-inset);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
  }
  th {
    text-align: left;
    padding: 5px 8px;
    font-size: 10px;
    font-weight: 600;
    letter-spacing: 0.07em;
    text-transform: uppercase;
    color: var(--fg-faint);
    border-bottom: 1px solid var(--line);
  }
  td {
    padding: 7px 8px;
    vertical-align: top;
    border-bottom: 1px solid var(--line-soft);
  }
  td.a {
    font: 12px var(--mono);
  }
  td.a :global(.p) {
    color: var(--fg-faint);
  }
  td.a :global(.s) {
    color: var(--ask);
    font-weight: 600;
  }
  td.a :global(.q) {
    color: var(--syn-str);
  }
  .keys {
    margin-top: 14px;
    font-size: 12px;
    color: var(--fg-faint);
  }
  kbd {
    font: 10px var(--mono);
    border: 1px solid var(--line);
    border-bottom-width: 2px;
    border-radius: 4px;
    padding: 0 4px;
  }
</style>
