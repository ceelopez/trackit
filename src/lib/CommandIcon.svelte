<script lang="ts">
  let {
    action,
    fallback,
  }: {
    action: string;
    fallback: string;
  } = $props();
</script>

<span class="command-glyph" aria-hidden="true">
  {#if action === "dashboard"}
    <svg viewBox="0 0 24 24"><path d="M4 19V9m5 10V5m5 14v-7m5 7V3" /></svg>
  {:else if action === "todos"}
    <svg viewBox="0 0 24 24"><path d="m4 12 4 4L20 5" /></svg>
  {:else if action === "projects"}
    <svg viewBox="0 0 24 24"><path d="M3 7.5h7l2-2h9v13H3z" /></svg>
  {:else if action === "focus"}
    <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="8" /><circle cx="12" cy="12" r="3" /><path d="M12 1v3m0 16v3M1 12h3m16 0h3" /></svg>
  {:else if action === "learning"}
    <svg viewBox="0 0 24 24"><path d="M4 5.5c3.2-.7 5.9 0 8 2.1v12c-2.1-2.1-4.8-2.8-8-2.1zM20 5.5c-3.2-.7-5.9 0-8 2.1m8-2.1v12c-3.2-.7-5.9 0-8 2.1" /></svg>
  {:else if action === "relax"}
    <svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="4" /><path d="M12 2v3m0 14v3M2 12h3m14 0h3M5 5l2 2m10 10 2 2M19 5l-2 2M7 17l-2 2" /></svg>
  {:else if action === "meditation"}
    <svg viewBox="0 0 24 24"><circle cx="12" cy="6" r="2.2" /><path d="M8 20c1.2-2.5 2.5-4 4-4s2.8 1.5 4 4M7 13c1.6 1.2 3.2 1.8 5 1.8s3.4-.6 5-1.8M9.5 9.5 7 13l-3 2m10.5-5.5L17 13l3 2" /></svg>
  {:else if action === "timer"}
    <svg viewBox="0 0 24 24"><circle cx="12" cy="13" r="8" /><path d="M12 9v4l3 2M9 2h6" /></svg>
  {:else if action === "stopwatch"}
    <svg viewBox="0 0 24 24"><circle cx="12" cy="13" r="8" /><path d="M12 9v4l3 2M9 2h6m7 5-2-2" /></svg>
  {:else if action === "gaming"}
    <svg viewBox="0 0 24 24"><path d="M7.5 8h9c2.8 0 4.8 2.1 5.2 5.1l.5 3.8c.3 2.1-2.1 3.4-3.6 1.9L16 16H8l-2.6 2.8c-1.5 1.5-3.9.2-3.6-1.9l.5-3.8C2.7 10.1 4.7 8 7.5 8Z" /><path d="M7 11v4m-2-2h4m7-1h.01m3 2h.01" /></svg>
  {:else if action === "settings"}
    <svg viewBox="0 0 24 24"><path d="M4 6h7m4 0h5M4 12h3m4 0h9M4 18h10m4 0h2" /><circle cx="13" cy="6" r="2" /><circle cx="9" cy="12" r="2" /><circle cx="16" cy="18" r="2" /></svg>
  {:else}
    <strong>{fallback.slice(0, 1).toUpperCase()}</strong>
  {/if}
</span>
