<script lang="ts">
  // The provider Svelte Flow's hooks need, around the canvas that uses them.
  import { SvelteFlowProvider } from "@xyflow/svelte";
  import DiagramFlow from "./DiagramFlow.svelte";
  import type { ComponentProps } from "svelte";

  let props: ComponentProps<typeof DiagramFlow> = $props();
</script>

<SvelteFlowProvider>
  <DiagramFlow {...props} />
</SvelteFlowProvider>
