#!/usr/bin/env python3
"""Every imported component must actually be rendered.

An import with no matching `<Component` in the markup is a feature that is wired
end to end and cannot be reached. `svelte-check` says nothing: the import is a
valid binding, the state that gates it is real, the button that sets that state
type-checks. Everything is correct except that nothing mounts.

This is not hypothetical. `HelpModal` was imported, `showHelp` was toggled by `?`
and by two buttons, and the `{#if showHelp}` block had been dropped — so pressing
`?` did nothing at all, through five commits, until someone went looking for a
shortcut they could not find.
"""
import os
import re
import sys

findings = []

for root, _, files in os.walk("src"):
    for name in sorted(files):
        if not name.endswith(".svelte"):
            continue
        path = os.path.join(root, name)
        text = open(path, encoding="utf-8").read()

        # Where the markup starts — an import cannot be "used" by the script block
        # referring to it, only by the template rendering it.
        for m in re.finditer(
            r'^\s*import\s+([A-Z][A-Za-z0-9_]*)\s+from\s+["\'][^"\']+\.svelte["\']',
            text,
            re.M,
        ):
            comp = m.group(1)
            # `<Comp`, `<Comp/>`, or dynamic `<svelte:component this={Comp}`.
            used = re.search(rf"<{re.escape(comp)}\b", text) or re.search(
                rf"this=\{{\s*{re.escape(comp)}\s*\}}", text
            )
            # Svelte Flow renders node and edge components from a type map —
            # `const nodeTypes = { ref: RefNode }` passed as `{nodeTypes}`. The
            # component counts as rendered only if the map is in it AND the map
            # reaches the markup: a registered type nobody passes is the same
            # unreachable feature this audit exists to catch.
            if not used:
                for mp in re.finditer(r"const\s+(\w+Types)\s*=\s*\{([^}]*)\}", text):
                    name, body = mp.group(1), mp.group(2)
                    passed = re.search(rf"\{{{name}\}}|\b{name}=\{{\s*{name}\s*\}}", text)
                    if passed and re.search(rf"\b{re.escape(comp)}\b", body):
                        used = True
                        break
            # Svelte's `mount(Comp, …)` — DocPane mounts a QueryCell into each
            # ```query fence of the note's rendered HTML, which no tag can reach.
            # Counted only when the call is in a function something calls: a
            # mount that never runs is the same unreachable feature.
            if not used:
                call = re.search(rf"\bmount\(\s*{re.escape(comp)}\s*,", text)
                if call:
                    fn = None
                    for f in re.finditer(r"function\s+(\w+)\s*\(", text[: call.start()]):
                        fn = f.group(1)
                    used = fn is None or len(re.findall(rf"\b{fn}\b", text)) > 1
            if not used:
                line = text[: m.start()].count("\n") + 1
                findings.append((path, line, comp))

for path, line, comp in findings:
    print(f"  UNMOUNTED  {os.path.basename(path)}:{line}  <{comp}> is imported but never rendered")

print(
    f"\n{len(findings)} imported component(s) never rendered"
    if findings
    else "\nEvery imported component is rendered."
)
sys.exit(1 if findings else 0)
