<script lang="ts">
  // The provider Svelte Flow's hooks need, around the canvas that uses them —
  // and the one way in from outside: `addRef`, for the code pane's *Create new
  // node*.
  import { SvelteFlowProvider } from "@xyflow/svelte";
  import DiagramFlow from "./DiagramFlow.svelte";
  import type { ComponentProps } from "svelte";

  let props: ComponentProps<typeof DiagramFlow> = $props();
  let flow = $state<ReturnType<typeof DiagramFlow> | null>(null);

  export function addRef(ref: string) {
    flow?.addRef(ref);
  }
</script>

<SvelteFlowProvider>
  <DiagramFlow bind:this={flow} {...props} />
</SvelteFlowProvider>
