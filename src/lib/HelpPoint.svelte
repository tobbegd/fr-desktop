<script lang="ts">
  import type { Snippet } from "svelte";
  import { helpMode } from "$lib/helpMode.svelte";

  type Corner = "tr" | "tl" | "br" | "bl";

  type Props = {
    number: number;
    text: string;
    /** Klasser på wrapper-diven — justera vid behov så layouten inte bryts (t.ex. "relative flex self-stretch"). */
    class?: string;
    /** Var tooltipen fäster horisontellt under/ovanför badgen. */
    tooltipAlign?: "left" | "right" | "center";
    /** Vilket hörn badgen sitter i. Byt bort från "tr" om högerkanten/toppen ligger nära skärm- eller fönsterkanten. */
    badgeCorner?: Corner;
    /** true = badgen sitter precis innanför hörnet (syns även nära fönsterkant). false (default) = badgen hänger halvvägs utanför elementet. */
    badgeInset?: boolean;
    /** Tooltipen visas ovanför badgen istället för under (bra när badgen sitter högst upp i fönstret). */
    tooltipBelow?: boolean;
    /** Extra klasser (t.ex. en translate) som flyttar bara badgen, utan att
     * påverka elementet HelpPoint pekar på eller tooltipen. */
    badgeClass?: string;
    /** Extra klasser (t.ex. en translate) som flyttar bara tooltipen, oberoende av badgen. */
    tooltipClass?: string;
    children: Snippet;
  };
  let {
    number, text, class: cls = "relative inline-block",
    tooltipAlign = "center", badgeCorner = "tr", badgeInset = false, tooltipBelow = false,
    badgeClass = "", tooltipClass = "",
    children,
  }: Props = $props();

  const alignClass: Record<string, string> = {
    left: "left-0",
    right: "right-0",
    center: "left-1/2 -translate-x-1/2",
  };

  const cornerClass: Record<Corner, string> = $derived({
    tr: badgeInset ? "top-1 right-1" : "-top-2 -right-2",
    tl: badgeInset ? "top-1 left-1" : "-top-2 -left-2",
    br: badgeInset ? "bottom-1 right-1" : "-bottom-2 -right-2",
    bl: badgeInset ? "bottom-1 left-1" : "-bottom-2 -left-2",
  });

  const tooltipPosClass = $derived(tooltipBelow
    ? `bottom-full ${alignClass[tooltipAlign]} mb-2`
    : `top-full ${alignClass[tooltipAlign]} mt-2`);
</script>

{#if helpMode.active}
  <div class="{cls}">
    {@render children()}
    <span
      class="peer/badge absolute {cornerClass[badgeCorner]} {badgeClass} z-40 flex items-center justify-center w-5 h-5 rounded-full bg-amber-500 text-zinc-950 text-[11px] font-bold leading-none ring-2 ring-zinc-950 select-none cursor-help"
    >{number}</span>
    <span
      class="pointer-events-none absolute {tooltipPosClass} {tooltipClass} w-60 px-2.5 py-1.5 text-xs rounded bg-zinc-800 border border-amber-500/70 text-zinc-200 whitespace-normal opacity-0 peer-hover/badge:opacity-100 transition-opacity delay-150 z-50"
    >{text}</span>
  </div>
{:else}
  <!-- Samma wrapper-div/class måste finnas även av-slaget, annars tappar
       barn som själva saknar positionering (och förlitar sig på class-propen
       här, t.ex. "absolute left-0 ...") sin plats när hjälpläget stängs av. -->
  <div class="{cls}">
    {@render children()}
  </div>
{/if}
