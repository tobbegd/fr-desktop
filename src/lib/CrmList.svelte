<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  // Listläge för CRM — fritextsök + statusfilter + lista över alla taggade
  // bolag. Ersätter gamla CrmTab.svelte/CrmPage.svelte: detta är nu ett läge
  // INUTI CrmManager.svelte istället för en egen sida, så "Redigera"/
  // "Redigera alla" kan växla till samma manager-panel för detaljerad
  // redigering utan att byta komponent/kontext.
  type CrmBolag = {
    orgnr: string;
    orgnamn: string;
    status: string;
    notis: string;
    aterkom_datum: string | null;
    uppdaterad: string;
  };

  type Props = {
    onEdit: (bolag: { orgnr: string; orgnamn: string }) => void;
    onEditAll: (bolag: { orgnr: string; orgnamn: string }[]) => void;
  };
  let { onEdit, onEditAll }: Props = $props();

  const STATUS_LABELS: Record<string, string> = {
    het: "Het",
    kall: "Kall",
    aterkom: "Återkomst senare",
  };

  const STATUS_COLORS: Record<string, { dot: string; text: string; border: string }> = {
    het:     { dot: "bg-red-500",    text: "text-red-400",    border: "border-red-900/60" },
    kall:    { dot: "bg-sky-400",    text: "text-sky-400",    border: "border-sky-900/60" },
    aterkom: { dot: "bg-amber-400",  text: "text-amber-400",  border: "border-amber-900/60" },
  };

  let rows = $state<CrmBolag[]>([]);
  let loading = $state(true);
  let statusFilter = $state<string>("alla");
  let sok = $state("");
  let statusDropdownOpen = $state(false);
  let statusTriggerEl = $state<HTMLButtonElement | null>(null);
  let statusDropdownPos = $state<{ x: number; y: number } | null>(null);
  const STATUS_FILTER_OPTIONS: { value: string; label: string }[] = [
    { value: "alla", label: "Alla statusar" },
    { value: "het", label: "Het" },
    { value: "kall", label: "Kall" },
    { value: "aterkom", label: "Återkomst senare" },
  ];
  function toggleStatusDropdown() {
    if (!statusDropdownOpen && statusTriggerEl) {
      const r = statusTriggerEl.getBoundingClientRect();
      statusDropdownPos = { x: r.left, y: r.bottom + 4 };
    }
    statusDropdownOpen = !statusDropdownOpen;
  }

  function todayIso(): string {
    return new Date().toISOString().slice(0, 10);
  }

  function isForfallen(r: CrmBolag): boolean {
    return r.status === "aterkom" && !!r.aterkom_datum && r.aterkom_datum <= todayIso();
  }

  export async function ladda() {
    loading = true;
    try {
      rows = await invoke<CrmBolag[]>("list_crm_bolag");
    } finally {
      loading = false;
    }
  }

  onMount(() => { ladda(); });

  const filtrerade = $derived.by(() => {
    let r = rows;
    if (statusFilter !== "alla") r = r.filter(x => x.status === statusFilter);
    if (sok.trim()) {
      const q = sok.trim().toLowerCase();
      r = r.filter(x => x.orgnamn.toLowerCase().includes(q) || x.orgnr.includes(q) || x.notis.toLowerCase().includes(q));
    }
    // Förfallna återkomster överst, sedan senast uppdaterad.
    return [...r].sort((a, b) => {
      const af = isForfallen(a) ? 1 : 0;
      const bf = isForfallen(b) ? 1 : 0;
      if (af !== bf) return bf - af;
      return b.uppdaterad.localeCompare(a.uppdaterad);
    });
  });

  const antalForfallna = $derived(rows.filter(isForfallen).length);

  async function removeBolag(orgnr: string) {
    await invoke("remove_crm_bolag", { orgnr });
    await ladda();
  }
</script>

<div class="flex h-full flex-col">
  <div class="px-5 py-3 border-b border-zinc-800 flex items-center gap-3 shrink-0">
    <div>
      <p class="text-sm font-medium text-zinc-200">CRM</p>
      <p class="text-xs text-zinc-500">
        {rows.length} taggade bolag
        {#if antalForfallna > 0}
          <span class="text-amber-400">· {antalForfallna} förfallen{antalForfallna !== 1 ? "a" : ""} återkomst</span>
        {/if}
      </p>
    </div>
    <div class="ml-auto flex items-center gap-2">
      <button
        type="button"
        bind:this={statusTriggerEl}
        onclick={toggleStatusDropdown}
        class="flex items-center gap-1.5 bg-zinc-800 border border-zinc-800 rounded px-2 py-1.5 text-xs text-zinc-200 hover:bg-zinc-700 focus:outline-none focus:border-zinc-600 cursor-pointer transition-colors"
      >
        <span>{STATUS_FILTER_OPTIONS.find(o => o.value === statusFilter)?.label ?? "Alla statusar"}</span>
        <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" class="transition-transform {statusDropdownOpen ? 'rotate-180' : ''}"><path d="M6 9l6 6 6-6"/></svg>
      </button>
      <input
        bind:value={sok}
        placeholder="Sök..."
        class="w-40 bg-zinc-900 border border-zinc-800 rounded px-2 py-1.5 text-xs text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-600"
      />
      {#if filtrerade.length > 1}
        <button
          class="text-xs rounded px-2 py-1.5 bg-zinc-800 hover:bg-zinc-700 text-zinc-200 transition-colors cursor-pointer whitespace-nowrap"
          onclick={() => onEditAll(filtrerade.map(r => ({ orgnr: r.orgnr, orgnamn: r.orgnamn })))}
        >Redigera alla ({filtrerade.length})</button>
      {/if}
    </div>
  </div>

  <div class="flex-1 overflow-y-auto">
    {#if loading}
      <p class="text-xs text-zinc-600 px-5 py-4">Laddar...</p>
    {:else if filtrerade.length === 0}
      <p class="text-xs text-zinc-600 px-5 py-4">
        {rows.length === 0 ? "Inga bolag taggade ännu. Högerklicka på en rad i sökresultaten för att sätta status." : "Inga träffar."}
      </p>
    {:else}
      {#each filtrerade as r}
        {@const colors = STATUS_COLORS[r.status]}
        {@const forfallen = isForfallen(r)}
        <div
          class="flex items-center gap-3 px-5 py-2.5 border-b border-zinc-800/50 bg-zinc-900/40 group
            {forfallen ? 'border-l-2 border-l-amber-400' : ''}"
        >
          <span class="w-2 h-2 rounded-full shrink-0 {colors?.dot ?? 'bg-zinc-600'}"></span>
          <div class="flex-1 min-w-0">
            <div class="flex items-center gap-2">
              <p class="text-sm text-zinc-200 truncate">{r.orgnamn || r.orgnr}</p>
              <span class="text-xs {colors?.text ?? 'text-zinc-500'} shrink-0">{STATUS_LABELS[r.status] ?? r.status}</span>
              {#if forfallen}
                <span class="text-xs text-amber-400 shrink-0">· Förfallen</span>
              {/if}
            </div>
            <p class="text-xs text-zinc-500 truncate">
              {r.orgnr}
              {#if r.aterkom_datum}· Återkom: {r.aterkom_datum}{/if}
              {#if r.notis}· {r.notis}{/if}
            </p>
          </div>
          <button
            class="opacity-0 group-hover:opacity-100 text-xs text-zinc-500 hover:text-zinc-200 transition-opacity cursor-pointer px-2 py-1"
            onclick={() => onEdit({ orgnr: r.orgnr, orgnamn: r.orgnamn })}
          >Redigera</button>
          <button
            class="opacity-0 group-hover:opacity-100 text-zinc-600 hover:text-red-400 text-xs transition-opacity cursor-pointer px-1"
            onclick={() => removeBolag(r.orgnr)}
          >✕</button>
        </div>
      {/each}
    {/if}
  </div>
</div>

<svelte:window onkeydown={(e) => { if (e.key === "Escape" && statusDropdownOpen) statusDropdownOpen = false; }} />

{#if statusDropdownOpen && statusDropdownPos}
  <div class="fixed inset-0 z-40" onclick={() => statusDropdownOpen = false}></div>
  <div
    class="fixed z-50 w-40 rounded-md border border-zinc-700 bg-zinc-800 shadow-xl py-1"
    style="left:{statusDropdownPos.x}px; top:{statusDropdownPos.y}px;"
  >
    {#each STATUS_FILTER_OPTIONS as { value, label }}
      <button
        type="button"
        onclick={() => { statusFilter = value; statusDropdownOpen = false; }}
        class="w-full text-left px-2.5 py-1.5 text-xs transition-colors cursor-pointer
          {statusFilter === value ? 'bg-zinc-700 text-white' : 'text-zinc-200 hover:bg-zinc-700'}"
      >{label}</button>
    {/each}
  </div>
{/if}
