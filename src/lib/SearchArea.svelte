<script lang="ts">
  import { onMount } from "svelte";
  import { modKey, shortcutLabel } from "$lib/platform";
  import { invoke } from "@tauri-apps/api/core";
  const tauri = invoke;
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { Store } from "@tauri-apps/plugin-store";
  import SqlEditor from "./SqlEditor.svelte";
  import ContextMenu from "./ContextMenu.svelte";
  import SnippetPanel from "./SnippetPanel.svelte";
  import HistoryPanel from "./HistoryPanel.svelte";
  import SchemaPanel from "./SchemaPanel.svelte";
  import ExportPanel from "./ExportPanel.svelte";
  import NyckeltaPanel from "./NyckeltaPanel.svelte";
  import KartaPanel from "./KartaPanel.svelte";
  import { debug } from "$lib/debug.svelte";
  import { buildSmartPrompt, buildChatPrompt, APP_HELP_TEXT, matchSniSynonyms, buildSniHint, type AiExpl, type SniSynonymRow } from "$lib/aiPrompt";
  import { incrementPendingAiCalls, loadPrefs, savePrefs } from "$lib/store";
  import { LAN_LIST } from "$lib/lan";
  import type { MenuItem } from "./MenuBar.svelte";
  import KontakterPanel from "./KontakterPanel.svelte";
  import CrmManager from "./CrmManager.svelte";
  import DashboardPanel from "./DashboardPanel.svelte";
  import HelpPoint from "$lib/HelpPoint.svelte";

  type Props = {
    dbPath: string;
    dbVersion?: number;
    onOpenAiSettings: () => void;
    onOpenMail?: () => void;
    showSqlEditor?: boolean;
    showDashboard?: boolean;
    actionMenuItems?: MenuItem[];
    mailMenuItems?: MenuItem[];
    kartaMenuItems?: MenuItem[];
    collapseSearch?: boolean;
  };
  let { dbPath, dbVersion = 0, onOpenAiSettings, onOpenMail, showSqlEditor = $bindable(false), showDashboard = $bindable(true), actionMenuItems = $bindable([]), mailMenuItems = $bindable([]), kartaMenuItems = $bindable([]), collapseSearch = true }: Props = $props();

  let showSnippets = $state(false);
  let showHistory = $state(false);
  let queryHistory = $state<string[]>([]);
  let historyStore: Store | null = null;

  const AI_SEARCH_TIPS = [
    'Skriv "med email" (eller "med telefon"/"med webbadress") för att bara få bolag där fältet faktiskt finns.',
    'Ange antal direkt i frågan, t.ex. "50 restauranger i Göteborg", för att styra hur många rader du får.',
    'Skriv "med karta" i frågan, t.ex. "taxi stockholm med karta", för att få bolag som kan visas på Karta-menyn.',
    `Växla till chat-läge med ${shortcutLabel("Ctrl+Space")} för att prata med AI:n och förfina en sökning istället för att söka direkt.`,
    'I chat-läge kan du säga "förfina min senaste sökning — lägg till X" så bygger AI:n vidare på föregående resultat.',
    'Sökresultat kan visas på karta via Karta-menyn — rita en polygon för att avgränsa ett geografiskt område.',
    'Dra i kryssrutan för att markera flera rader snabbt, eller shift-klicka för att markera ett helt intervall.',
    'Högerklicka på en rad för fler alternativ: öppna webbadress, kopiera, exportera.',
    'Spara ett sökresultat i en brevsäck via Åtgärder-menyn för att skicka mailutskick senare.',
    'Vill du se och redigera SQL-koden direkt? Slå på "Visa SQL-editor" i menyn Fönster.',
    'Omsättning, resultat och antal anställda finns redan på varje bolag — fråga t.ex. "bolag med omsättning över 10 miljoner". Vill du ha historik över flera år, be om det specifikt, t.ex. "nettoomsättning senaste 3 åren".',
    'Vill du se alla kolumner som går att söka på? Slå på "Visa SQL-editor" i menyn Fönster och klicka sedan "Visa schema".',
    'Du kan även bara skriva "visa alla kolumner som går att söka" i chat-läget, så listar AI:n dem direkt i svaret — utan att öppna SQL-editorn.',
  ];
  let tipIndex = $state(Math.floor(Math.random() * AI_SEARCH_TIPS.length) - 1);
  let tipsDismissed = $state(false);
  function showNextTip() {
    if (tipsDismissed) return;
    tipIndex = (tipIndex + 1) % AI_SEARCH_TIPS.length;
  }
  async function dismissTips() {
    tipsDismissed = true;
    tipIndex = -1;
    await historyStore?.set("tipsDismissed", true);
    await historyStore?.save();
  }
  async function enableTips() {
    tipsDismissed = false;
    tipIndex = Math.floor(Math.random() * AI_SEARCH_TIPS.length);
    await historyStore?.set("tipsDismissed", false);
    await historyStore?.save();
  }
  let blinkSnippet = $state(false);
  let showSchema = $state(false);
  let blinkTimer: ReturnType<typeof setTimeout> | null = null;
  let sqlQuery = $state("");

  // AI
  const aiReady = true;
  let aiQuery = $state("");
  let aiRunning = $state(false);
  let aiError = $state("");
  let aiColumnCorrection = $state("");
  let aiInfo = $state("");
  let aiInfoSql = $state("");
  let aiMode = $state<"sql" | "chat">("sql");
  let aiInput = $state<HTMLTextAreaElement | null>(null);
  let offsetInput = $state<HTMLInputElement | null>(null);
  let limitInput = $state<HTMLInputElement | null>(null);
  let aiInputFocused = $state(false);
  let chatMessages = $state<{ question: string; answer: string; ts: string; corrected?: boolean }[]>([]);
  let latestSqlBtn = $state<HTMLButtonElement | null>(null);

  const aiQueryByMode: Record<string, string> = { sql: "", chat: "" };

  const AI_INPUT_MIN_H = 64;
  const AI_INPUT_MAX_H = 96; // ~3 rader
  function resizeAiInput() {
    if (!aiInput) return;
    aiInput.style.height = "0px";
    const h = Math.max(AI_INPUT_MIN_H, Math.min(aiInput.scrollHeight, AI_INPUT_MAX_H));
    aiInput.style.height = h + "px";
    aiInput.style.overflowY = h >= AI_INPUT_MAX_H ? "auto" : "hidden";
  }

  function switchMode(mode: "sql" | "chat") {
    aiQueryByMode[aiMode] = aiQuery;
    aiMode = mode;
    aiQuery = mode === 'chat' ? "" : aiQueryByMode[mode];
    aiInfo = "";
    aiInfoSql = "";
    if (mode === 'chat') showSnippets = false;
    setTimeout(() => { aiInput?.focus(); aiInput?.select(); }, 0);
  }
  export function triggerHelp() {
    switchMode('chat');
    aiQuery = "hjälp";
    setTimeout(() => runAiQuery(), 50);
  }

  let schema = $state<Record<string, string[]>>({});
  let aiExpl = $state<AiExpl>({});
  async function loadSchema() {
    if (!dbPath) return;
    try {
      [schema, aiExpl] = await Promise.all([
        tauri<Record<string, string[]>>("get_schema", { dbPath }),
        tauri<AiExpl>("get_ai_explanations", { dbPath }).catch(() => ({} as AiExpl)),
      ]);
    } catch {}
  }

  $effect(() => {
    // dbVersion i beroendelistan: dbPath pekar alltid på samma fil på disk
    // (skrivs över vid nedladdning), så en ny nedladdning ändrar INTE
    // dbPath-strängen — utan dbVersion skulle schema/stats aldrig läsas om
    // förrän appen startas om.
    dbVersion;
    if (dbPath) loadSchema();
  });

  // Klartextförklaring för rått kodade SCB-fält — visas som tooltip på
  // cellvärdet i resultattabellen (se db_export.go:s ai_expl-text för
  // kolumnen som helhet — detta är bara per-kod-värdet, "9"/"2"/etc,
  // utan att behöva hovra kolumnrubriken och leta upp rätt kod i texten).
  const CODE_VALUE_LABELS: Record<string, Record<string, string>> = {
    ftg_stat: { "0": "Har aldrig varit verksam", "1": "Verksam", "9": "Ej verksam (ingen moms/arbetsgivare/F-skatt — oberoende av Bolagsverkets aktiv-status)" },
    je_stat: { "1": "Registrerad hos Skatteverket", "2": "Registrerad på annat sätt (t.ex. värdepappersfond)", "9": "Ingår inte längre i SCB:s population" },
    reklamsparr: { "1": "Tar emot reklam (ej spärrat)", "2": "Har frånsagt sig reklam (spärrat)" },
  };

  // Rena visningsnamn för kolumnrubriker som annars ser inkonsekventa ut i
  // tabellen (testrapport: "sateslän" bredvid "sateskommun" — bara den ena
  // har ä). Ändrar BARA vad som visas i <th>; den faktiska databaskolumnen,
  // SQL och AI-prompterna refererar fortfarande till "sateskommun".
  const COLUMN_DISPLAY_LABELS: Record<string, string> = {
    sateskommun: "sätekommun",
  };
  function columnLabel(col: string): string {
    return COLUMN_DISPLAY_LABELS[col] ?? col;
  }

  let aiQueryHistory = $state<string[]>([]);

  const _historyPalette = ['#ff3366', '#ffcc00', '#00ff88', '#a78bfa', '#38bdf8', '#fb923c'];
  function _historyColor(q: string, prev: string | null): string {
    let h = 0;
    for (let i = 0; i < q.length; i++) h = (h * 31 + q.charCodeAt(i)) & 0xfffffff;
    const avail = _historyPalette.filter(c => c !== prev);
    return avail[Math.abs(h) % avail.length];
  }
  const aiHistoryColors = $derived.by(() => {
    const out: string[] = [];
    for (const q of aiQueryHistory) out.push(_historyColor(q, out.at(-1) ?? null));
    return out;
  });

  async function loadHistory() {
    historyStore = await Store.load("history.json");
    queryHistory = (await historyStore.get<string[]>("queries")) ?? [];
    aiQueryHistory = (await historyStore.get<string[]>("aiQueries")) ?? [];
    tipsDismissed = (await historyStore.get<boolean>("tipsDismissed")) ?? false;
  }

  async function addToHistory(sql: string) {
    const trimmed = sql.trim();
    if (!trimmed || queryHistory.includes(trimmed)) return;
    queryHistory = [trimmed, ...queryHistory].slice(0, 20);
    await historyStore?.set("queries", queryHistory);
    await historyStore?.save();
  }

  async function removeFromHistory(sql: string) {
    queryHistory = queryHistory.filter(q => q !== sql);
    await historyStore?.set("queries", queryHistory);
    await historyStore?.save();
  }

  async function addToAiHistory(query: string) {
    const trimmed = query.trim();
    if (!trimmed) return;
    aiQueryHistory = [trimmed, ...aiQueryHistory.filter(q => q !== trimmed)].slice(0, 20);
    await historyStore?.set("aiQueries", aiQueryHistory);
    await historyStore?.save();
  }

  async function removeFromAiHistory(query: string) {
    aiQueryHistory = aiQueryHistory.filter(q => q !== query);
    await historyStore?.set("aiQueries", aiQueryHistory);
    await historyStore?.save();
  }

  $effect(() => { loadHistory(); loadSnippetStore(); });

  // Quick-save
  type SnippetTab = { id: string; name: string; snippets: { id: string; name: string; sql: string }[] };
  let snippetStore: Store | null = null;
  let quickSaveTabs = $state<{ id: string; name: string }[]>([]);
  let quickSaveGroupId = $state<string | null>(null);
  let quickSaveOpen = $state(false);
  let quickSaveName = $state("");
  let quickSaveCreatingNew = $state(false);
  let quickSaveNewGroupName = $state("");
  let quickSaveGroupFilter = $state("");
  let quickSaveBusy = $state(false);
  let quickSaveDone = $state(false);
  let quickSaveActive = $state(false);
  let quickSaveKey = $state(0);
  let quickSaveAnchorEl = $state<HTMLElement | null>(null);
  let quickSavePopoverPos = $state<{ x: number; y: number } | null>(null);

  let sqlToolbarEl = $state<HTMLElement | null>(null);
  let schemaTriggerEl = $state<HTMLButtonElement | null>(null);
  let sqlDropdownPos = $state<{ x: number; y: number; right: number; width: number; maxHeight: number } | null>(null);
  function positionSqlDropdown(el?: HTMLElement | null) {
    const target = el ?? sqlToolbarEl;
    if (!target) return;
    const r = target.getBoundingClientRect();
    const y = r.bottom + 4;
    sqlDropdownPos = { x: r.left, right: window.innerWidth - r.right, y, width: r.width, maxHeight: window.innerHeight - y - 16 };
  }

  async function loadSnippetStore() {
    snippetStore = await Store.load("snippets.json");
    await refreshSnippetTabs();
    const lastId = await snippetStore.get<string>("lastUsedGroupId");
    if (lastId && quickSaveTabs.some(t => t.id === lastId)) quickSaveGroupId = lastId;
    else if (quickSaveTabs.length > 0) quickSaveGroupId = quickSaveTabs[0].id;
  }

  async function refreshSnippetTabs() {
    const tabs = await snippetStore?.get<SnippetTab[]>("tabs") ?? [];
    quickSaveTabs = tabs.map(t => ({ id: t.id, name: t.name }));
  }

  function openQuickSave() {
    quickSaveName = aiQuery.trim().split('\n')[0];
    quickSaveCreatingNew = false;
    quickSaveNewGroupName = "";
    quickSaveGroupFilter = "";
    quickSaveDone = false;
    refreshSnippetTabs();
    if (quickSaveAnchorEl) {
      const r = quickSaveAnchorEl.getBoundingClientRect();
      quickSavePopoverPos = { x: r.left, y: r.bottom + 8 };
    }
    quickSaveOpen = true;
  }

  async function doQuickSave() {
    if (!quickSaveName.trim() || !sqlQuery.trim() || !snippetStore) return;
    if (!quickSaveGroupId && !quickSaveCreatingNew) return;
    quickSaveBusy = true;
    const allTabs = await snippetStore.get<SnippetTab[]>("tabs") ?? [];
    let targetId = quickSaveGroupId;
    if (quickSaveCreatingNew) {
      const newName = quickSaveNewGroupName.trim() || quickSaveName.trim();
      const newTab: SnippetTab = { id: crypto.randomUUID(), name: newName, snippets: [] };
      allTabs.push(newTab);
      targetId = newTab.id;
    }
    const snippet = { id: crypto.randomUUID(), name: quickSaveName.trim(), sql: sqlQuery.trim() };
    const updatedTabs = allTabs.map(t =>
      t.id === targetId ? { ...t, snippets: [...t.snippets, snippet] } : t
    );
    await snippetStore.set("tabs", updatedTabs);
    await snippetStore.set("lastUsedGroupId", targetId);
    await snippetStore.save();
    quickSaveGroupId = targetId;
    quickSaveTabs = updatedTabs.map(t => ({ id: t.id, name: t.name }));
    quickSaveBusy = false;
    quickSaveDone = true;
    setTimeout(() => { quickSaveOpen = false; quickSaveDone = false; quickSaveActive = false; }, 700);
  };
  function hscroll(node: HTMLElement) {
    function onWheel(e: WheelEvent) {
      if (!e.shiftKey) return;
      e.preventDefault();
      node.scrollLeft += e.deltaY !== 0 ? e.deltaY : e.deltaX;
    }
    node.addEventListener("wheel", onWheel, { passive: false });
    return { destroy() { node.removeEventListener("wheel", onWheel); } };
  }
  function rowscroll(node: HTMLElement, rowHeight: number = 28) {
    let cooling = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    function onWheel(e: WheelEvent) {
      if (e.deltaY === 0) return;
      e.preventDefault();
      // Ett fysiskt hjul-klick kan sprida ut sig över flera wheel-events (upp till
      // ~150ms mellanrum på vissa system). Scrolla bara på det första i en sådan
      // "burst" och ignorera resten tills det varit tyst en stund.
      if (!cooling) {
        node.scrollTop += Math.sign(e.deltaY) * rowHeight;
        cooling = true;
      }
      clearTimeout(timer);
      timer = setTimeout(() => { cooling = false; }, 150);
    }
    node.addEventListener("wheel", onWheel, { passive: false });
    return { destroy() { node.removeEventListener("wheel", onWheel); clearTimeout(timer); } };
  }

  let aiOffset = $state(0);
  let aiLimit = $state(300);

  let selectedLan = $state(new Set<string>());
  let lanDropdownOpen = $state(false);
  let lanTriggerEl = $state<HTMLButtonElement | null>(null);
  let lanDropdownPos = $state<{ x: number; y: number } | null>(null);

  // SNI-branschfilter — samma mönster som Län-filtret ovan, men koderna
  // laddas från sni_codes-tabellen i exporten (se db_export.go writeSniCodes)
  // istället för en hårdkodad lista, eftersom SNI har ~1700 koder.
  let sniCodes = $state<{ kod: string; namn: string }[]>([]);
  let sniSynonyms = $state<SniSynonymRow[]>([]);
  let selectedSni = $state(new Set<string>());
  let sniDropdownOpen = $state(false);
  let sniTriggerEl = $state<HTMLButtonElement | null>(null);
  let sniDropdownPos = $state<{ x: number; y: number } | null>(null);
  let sniSearchQuery = $state("");
  const sniFiltered = $derived.by(() => {
    const q = sniSearchQuery.trim().toLowerCase();
    if (!q) return sniCodes.slice(0, 200);
    return sniCodes
      .filter(c => c.kod.startsWith(q) || c.namn.toLowerCase().includes(q))
      .slice(0, 200);
  });
  async function loadSniCodes() {
    try {
      const res = await tauri<{ columns: string[]; rows: unknown[][] }>(
        "query_db",
        { dbPath, sql: "SELECT kod, benamning FROM sni_codes ORDER BY kod" }
      );
      sniCodes = res.rows.map(r => ({ kod: String(r[0]), namn: String(r[1]) }));
    } catch {
      // Äldre nedladdad databas kan sakna sni_codes-tabellen — degraderar
      // tyst till en tom lista (knappen visas men dropdownen blir tom)
      // istället för att krascha hela sökvyn.
      sniCodes = [];
    }
  }
  // sni_synonymer (AI-genererade vardagsord→SNI-kod-synonymer, kopierade in
  // i exporten från Postgres, se foretagsregistret-dev-skillens
  // sni-synonym-generation.md) — laddas en gång, används som hint-källa för
  // AI-fritextsökningen (matchSniSynonyms/buildSniHint, se runAiQuery).
  // Äldre nedladdad databas kan sakna tabellen — degraderar tyst till en
  // tom lista (ingen hint skickas, AI-sökningen funkar som innan).
  async function loadSniSynonyms() {
    try {
      sniSynonyms = await tauri<SniSynonymRow[]>("get_sni_synonyms", { dbPath });
    } catch {
      sniSynonyms = [];
    }
  }
  function closeSniDropdown() {
    sniDropdownOpen = false;
    sniSearchQuery = "";
    reapplyAiQueryParams(false, true);
  }
  function toggleSniDropdown() {
    if (!sniDropdownOpen && sniTriggerEl) {
      const r = sniTriggerEl.getBoundingClientRect();
      // Höger-ankrad (växer åt vänster) istället för vänster-ankrad —
      // SNI-knappen sitter längst till höger i filterraden, så en
      // vänster-ankrad w-80-panel sköt ut om skärmkanten. Samma princip
      // som Schema-panelen (sqlDropdownPos.right) använder.
      sniDropdownPos = { x: window.innerWidth - r.right, y: r.bottom + 4 };
      sniDropdownOpen = true;
    } else {
      closeSniDropdown();
    }
  }
  function toggleSni(kod: string) {
    const next = new Set(selectedSni);
    if (next.has(kod)) next.delete(kod); else next.add(kod);
    selectedSni = next;
  }
  // Prefix-matchning (LIKE 'kod%') över sni_1/sni_2/sni_3 — en kod kan
  // sitta i vilken som av de tre kolumnerna (se fr-desktop-dev-skillens
  // "Fixed (2026-11)"-anteckning om SNI-sökning), och prefix istället för
  // exakt likhet eftersom bolag.sni_X lagrar SCB:s fulla 5-siffriga kod
  // medan dropdownen även erbjuder kortare avdelnings-/grupp-koder (t.ex. "62").
  function applySniFilter(sql: string): string {
    if (selectedSni.size === 0) return sql;
    const perCode = [...selectedSni].map(kod =>
      `(sni_1 LIKE '${kod}%' OR sni_2 LIKE '${kod}%' OR sni_3 LIKE '${kod}%')`
    );
    const cond = perCode.join(" OR ");
    const clauseMatch = /\b(ORDER BY|GROUP BY)\b/i.exec(sql);
    const endIdx = clauseMatch ? clauseMatch.index : sql.length;
    const rest = sql.slice(endIdx);
    const whereMatch = /\bWHERE\b/i.exec(sql);
    if (whereMatch) {
      const body = sql.slice(whereMatch.index + whereMatch[0].length, endIdx).trim();
      return sql.slice(0, whereMatch.index) + `WHERE (${body}) AND (${cond}) ${rest}`;
    }
    return sql.slice(0, endIdx).trim() + ` WHERE (${cond}) ${rest}`;
  }
  // Bas-SQL:n (utan länfilter, utan LIMIT/OFFSET) från senaste AI-genererade
  // sökning — sparas så vi kan köra om EXAKT samma fråga med ett nytt
  // länfilter när användaren stänger länlistan, utan att behöva fråga AI:n
  // igen. Tom sträng = ingen AI-fråga körd sen senast (karta/snippet/manuell
  // SQL), då ska länfiltret inte auto-tillämpas.
  let lastAiBaseSql = $state("");
  // Nyckel över allt som kan ändra en körd AI-fråga lokalt (länfilter + Start +
  // Antal) — jämförs i reapplyAiQueryParams så Tab mellan Start/Antal-fälten
  // (vilket triggar blur utan att användaren ändrat något) inte kör om i onödan.
  let lastAppliedParamsKey = $state("");
  function closeLanDropdown() {
    lanDropdownOpen = false;
    reapplyAiQueryParams(false, true);
  }
  function toggleLanDropdown() {
    if (!lanDropdownOpen && lanTriggerEl) {
      const r = lanTriggerEl.getBoundingClientRect();
      lanDropdownPos = { x: r.left, y: r.bottom + 4 };
      lanDropdownOpen = true;
    } else {
      closeLanDropdown();
    }
  }
  // Kör om senaste AI-fråga lokalt med nuvarande Start/Antal/länfilter, utan
  // att fråga AI:n igen. Samma mönster som länfiltret — tomt lastAiBaseSql
  // betyder att senaste sökning inte kom från AI-sökfältet (manuell SQL,
  // karta, snippet, historik), då rör vi inget. Dedupe-nyckeln gör att
  // upprepade blur/Tab-händelser utan faktisk ändring inte kör om i onödan.
  // fallbackToNewSearch: om inget resultat finns ännu (första sökningen),
  // bete sig som tidigare Enter-hantering gjorde — starta en ny AI-sökning
  // om sökfältet har text, annars fokusera det. Används bara från Enter,
  // inte från blur (att hoppa fokus till sökfältet vid blur vore konstigt).
  // triggerFromFilterChange: bara satt när denna triggas av att Län/SNI-
  // dropdownen stängdes (closeLanDropdown/closeSniDropdown) — DÅ, och
  // bara då, ska ett tomt-men-oskickat sökfält eller ett rent filterval
  // (utan text alls) starta en sökning på egen hand. Vanligt blur på
  // Start/Antal-fälten ska INTE plötsligt börja trigga AI-sökningar bara
  // för att användaren råkar ha oskickad text i sökfältet.
  function reapplyAiQueryParams(fallbackToNewSearch = false, triggerFromFilterChange = false) {
    // triggerFromFilterChange: Län/SNI-dropdownen stängdes — vad som ska
    // hända avgörs ALLTID av vad som faktiskt står i sökfältet just nu,
    // oavsett om en äldre, orelaterad lastAiBaseSql råkar finnas kvar från
    // en tidigare sökning i samma session (annars läggs filtret ovanpå
    // den gamla frågan och ger felaktigt 0 rader — se bugg 2026-12 där
    // "SNI 171 + Värmland" gav 0 träffar trots 8 riktiga pappersbolag,
    // eftersom lastAiBaseSql fortfarande pekade på en tidigare, rensad
    // sökning). Denna gren körs FÖRE lastAiBaseSql-kollen av just den
    // anledningen — den ska inte kunna "ärva" en stale bas-fråga.
    if (triggerFromFilterChange) {
      // (a) Sökfältet har OSKICKAD text (användaren skrev något men har
      //     inte tryckt Enter än) — Län/SNI-valet ska trigga EN AI-
      //     sökning med den texten, inte ignorera den eller ärva en
      //     gammal fråga. runAiQuery() tillämpar redan Län/SNI-filtren.
      if (aiQuery.trim() && aiReady && !aiRunning) {
        runAiQuery();
        return;
      }
      // (b) Sökfältet är helt tomt och ett Län/SNI-filter valts — det är
      //     fortfarande en fullgod, avsiktlig sökning ("alla bolag i
      //     Värmland med SNI 62"), inte ett no-op och inte en förfining
      //     av en äldre fråga. Bygg alltid en FRÄSCH bas-fråga
      //     (SELECT * FROM bolag) och kör filtren direkt.
      if (selectedLan.size > 0 || selectedSni.size > 0) {
        const withFilters = applySniFilter(applyLanFilter("SELECT * FROM bolag"));
        sqlQuery = withFilters + `\nLIMIT ${aiLimit}${aiOffset > 0 ? ' OFFSET ' + aiOffset : ''}`;
        lastAiBaseSql = "SELECT * FROM bolag";
        lastAppliedParamsKey = `${[...selectedLan].sort().join(",")}|${[...selectedSni].sort().join(",")}|${aiOffset}|${aiLimit}`;
        runQuery(true);
        return;
      }
      // (c) Tomt sökfält och inget filter valt — inget att göra.
      return;
    }
    if (!result || !lastAiBaseSql) {
      if (fallbackToNewSearch) {
        if (aiQuery.trim() && aiReady && !aiRunning) runAiQuery();
        else aiInput?.focus();
      }
      return;
    }
    const currentKey = `${[...selectedLan].sort().join(",")}|${[...selectedSni].sort().join(",")}|${aiOffset}|${aiLimit}`;
    if (currentKey === lastAppliedParamsKey) return;
    lastAppliedParamsKey = currentKey;
    const withLan = applySniFilter(applyLanFilter(lastAiBaseSql));
    sqlQuery = withLan + `\nLIMIT ${aiLimit}${aiOffset > 0 ? ' OFFSET ' + aiOffset : ''}`;
    runQuery(false);
  }
  function toggleLan(code: string) {
    const next = new Set(selectedLan);
    if (next.has(code)) next.delete(code); else next.add(code);
    selectedLan = next;
  }
  // Lägger till ett sateslän-villkor i AI:ns genererade SQL — kringgår AI:t helt så
  // valet alltid tillämpas exakt, oavsett hur AI:t tolkar frågan.
  // Den befintliga WHERE-kroppen omsluts alltid med parenteser innan AND läggs på,
  // annars kan SQL:ens AND/OR-precedens göra att länfiltret bara gäller sista OR-grenen.
  function applyLanFilter(sql: string): string {
    if (selectedLan.size === 0) return sql;
    const cond = `sateslän IN (${[...selectedLan].map(c => `'${c}'`).join(", ")})`;
    const clauseMatch = /\b(ORDER BY|GROUP BY)\b/i.exec(sql);
    const endIdx = clauseMatch ? clauseMatch.index : sql.length;
    const rest = sql.slice(endIdx);
    const whereMatch = /\bWHERE\b/i.exec(sql);
    if (whereMatch) {
      const body = sql.slice(whereMatch.index + whereMatch[0].length, endIdx).trim();
      return sql.slice(0, whereMatch.index) + `WHERE (${body}) AND ${cond} ${rest}`;
    }
    return sql.slice(0, endIdx).trim() + ` WHERE ${cond} ${rest}`;
  }

  let startTipTimer: ReturnType<typeof setTimeout> | undefined;
  let startTipVisible = $state(false);
  function startTipEnter() { startTipTimer = setTimeout(() => { startTipVisible = true; }, 700); }
  function startTipLeave() { clearTimeout(startTipTimer); startTipVisible = false; }

  let antalTipTimer: ReturnType<typeof setTimeout> | undefined;
  let antalTipVisible = $state(false);
  function antalTipEnter() { antalTipTimer = setTimeout(() => { antalTipVisible = true; }, 700); }
  function antalTipLeave() { clearTimeout(antalTipTimer); antalTipVisible = false; }

  let running = $state(false);
  let error = $state("");
  let result = $state<{ columns: string[]; rows: unknown[][]; truncated: boolean } | null>(null);
  let searchVisible = $state(true);
  $effect(() => { if (!result || !collapseSearch || aiMode === 'chat') searchVisible = true; });
  $effect(() => { aiQuery; setTimeout(resizeAiInput, 0); });
  $effect(() => { if (result !== null) showDashboard = false; });
  $effect(() => { if (showDashboard) { result = null; error = ""; } });
  let pageSize = $state(200);
  let currentPage = $state(0);

  const pageSizes = [200, 400, 800];

  let selectedRows = $state(new Set<number>());
  let hiddenColsExpanded = $state(false);
  let dragging = $state(false);
  let dragAdding = $state(true);
  let excludedRows = $state(new Set<number>());
  let hiddenCols = $state(new Set<string>());
  let colFilters = $state<Record<string, string>>({});
  // Kolumner som läget (Kompakt/Standard) skulle gömma men användaren ändå
  // bett om att visa igen via pill-klick. Nollställs när läget byts eller
  // en ny sökning körs — annars skulle "visa igen"-val spöka kvar mellan
  // helt orelaterade sökningar/lägen.
  let modeShownOverride = $state(new Set<string>());

  // Kolumnläge (Kompakt/Standard/Alla) — styr vilka av de FAKTISKT
  // returnerade kolumnerna som visas i resultattabellen. Påverkar ALDRIG
  // vilken SQL som körs eller vilka kolumner servern/AI:n returnerar — om
  // användaren uttryckligen bett om specifika kolumner (t.ex. "visa endast
  // kolumn postort") innehåller result.columns bara dessa, och läget hittar
  // då inget att gömma bland dem. Sparas i prefs, kommer ihåg mellan starter.
  type ColumnMode = "kompakt" | "standard" | "alla";
  let columnMode = $state<ColumnMode>("kompakt");
  const COLUMN_MODE_ORDER: ColumnMode[] = ["kompakt", "standard", "alla"];
  const COLUMN_MODE_LABELS: Record<ColumnMode, string> = { kompakt: "Kompakt", standard: "Standard", alla: "Alla" };

  // Kompakt: det viktigaste för att identifiera/kontakta ett bolag.
  const COMPACT_COLUMNS = new Set([
    "orgnr", "orgnamn", "orgform", "postort", "gatuadress",
    "webbadress", "email", "telefon",
  ]);
  // Standard: Kompakt + bransch/verksamhet/ekonomi/teknik — det mesta man
  // filtrerar/säljer på, men inte kartkoordinater, SCB-interna koder eller
  // råa SNI-nummer.
  const STANDARD_COLUMNS = new Set([
    ...COMPACT_COLUMNS,
    "aktiv", "postnummer",
    "sni_1_namn", "sni_2_namn", "verksamhet", "registreringsdatum",
    "nettoomsattning", "arets_resultat", "medelantal_anstallda",
    "web_platform", "mx_provider", "ns_provider", "har_kontakter",
  ]);

  function columnsForMode(mode: ColumnMode): Set<string> | null {
    if (mode === "kompakt") return COMPACT_COLUMNS;
    if (mode === "standard") return STANDARD_COLUMNS;
    return null; // "alla" — ingen gömning
  }

  // Kolumner som ska gömmas för AKTUELLT läge, bland de kolumner som
  // faktiskt finns i senaste resultatet. Lagd ovanpå manuellt gömda
  // kolumner (hiddenCols) snarare än att skriva över dem.
  // Om frågan uttryckligen valt specifika kolumner (SELECT kol1, kol2, ...
  // istället för SELECT *) ska kolumnläget inte gömma NÅGON av dem — annars
  // kan t.ex. "visa endast kolumn sateslän" ändå osynligt gömma just den
  // kolumnen om den inte ingår i Kompakt/Standard-listan.
  const hasExplicitColumnList = $derived(!/^\s*SELECT\s+(DISTINCT\s+)?\*/i.test(sqlQuery));
  const modeHiddenCols = $derived.by(() => {
    if (!result || hasExplicitColumnList) return new Set<string>();
    const allowed = columnsForMode(columnMode);
    if (!allowed) return new Set<string>();
    return new Set(result.columns.filter(c => !allowed.has(c) && !modeShownOverride.has(c)));
  });

  function cycleColumnMode() {
    const idx = COLUMN_MODE_ORDER.indexOf(columnMode);
    columnMode = COLUMN_MODE_ORDER[(idx + 1) % COLUMN_MODE_ORDER.length];
    modeShownOverride = new Set();
    savePrefs({ columnMode });
  }
  // Lysande text per läge — grön (kompakt), gul (standard), ingen (alla). Samma stil som Sök/Hjälp-tabben.
  const COLUMN_MODE_TEXT_CLASS: Record<ColumnMode, string> = {
    kompakt: "text-green-400",
    standard: "text-yellow-400",
    alla: "text-zinc-500 hover:text-zinc-300",
  };
  const COLUMN_MODE_TEXT_GLOW: Record<ColumnMode, string> = {
    kompakt: "text-shadow: 0 0 8px #00ff88",
    standard: "text-shadow: 0 0 8px #fbbf24",
    alla: "",
  };
  const COLUMN_MODE_DESC: Record<ColumnMode, string> = {
    kompakt: "Kompakt — visar bara det viktigaste: orgnr, namn, bolagsform, adress, webb, email, telefon",
    standard: "Standard — Kompakt plus bransch, verksamhet, ekonomi och teknik-signaler",
    alla: "Alla — visar samtliga kolumner i resultatet, ingen gömning",
  };
  let contextMenu = $state<{ x: number; y: number; rowIdx: number; cellValue?: string; url?: string } | null>(null);
  let nyckeltaPanel = $state<{ orgnr: string; orgnamn: string } | null>(null);
  let kontakterPanel = $state<{ orgnr: string; orgnamn: string } | null>(null);
  let kartaPanel = $state<{ orgnr: string; orgnamn: string; lat: number | null; lon: number | null; postort_lat: number | null; postort_lon: number | null; postort: string | null; gatuadress: string | null }[] | null>(null);
  let kartaSearch = $state(false);

  // CRM — status/färg per orgnr, laddas lokalt (mailutskick.db) och matchas
  // på orgnr mot aktuellt sökresultat. Oberoende av vilken bolagsdatabas
  // som laddats ner.
  let crmByOrgnr = $state<Map<string, { status: string; notis: string; aterkom_datum: string | null }>>(new Map());
  const CRM_LABELS: Record<string, string> = { het: "Het", kall: "Kall", aterkom: "Återkomst senare" };
  const CRM_BORDER: Record<string, string> = { het: "border-l-red-500", kall: "border-l-sky-400", aterkom: "border-l-amber-400" };
  // Används för att färga själva markeringsrutan (checkboxen) längst till
  // vänster istf en separat prick — bg+border matchar statusfärgen.
  const CRM_BOX: Record<string, string> = { het: "bg-red-500 border-red-500", kall: "bg-sky-400 border-sky-400", aterkom: "bg-amber-400 border-amber-400" };

  async function loadCrm() {
    try {
      const rows = await tauri<{ orgnr: string; status: string; notis: string; aterkom_datum: string | null }[]>("list_crm_bolag");
      crmByOrgnr = new Map(rows.map(r => [r.orgnr, { status: r.status, notis: r.notis, aterkom_datum: r.aterkom_datum }]));
    } catch {
      crmByOrgnr = new Map();
    }
  }

  onMount(() => {
    loadCrm();
    loadPrefs().then(p => { columnMode = p.columnMode; });
  });

  // sniCodes/sniSynonyms måste läsas om varje gång dbPath ändras, inte bara
  // vid första mount — "Uppdatera databas" byter ut dbPath i runtime utan
  // att remounta SearchArea, så en onMount-only load skulle fortsätta visa
  // (eller matcha mot) den GAMLA filens data efter en uppdatering.
  $effect(() => {
    void dbPath;
    loadSniCodes();
    loadSniSynonyms();
  });

  async function setCrmStatus(orgnr: string, orgnamn: string, status: string) {
    await tauri("set_crm_status", { orgnr, orgnamn, status, notis: "", aterkomDatum: null });
    await loadCrm();
  }

  function onKartaSearchResult(orgnrs: string[]) {
    kartaSearch = false;
    if (orgnrs.length === 0) return;
    const inList = orgnrs.map(o => `'${o.replace(/'/g, "''")}'`).join(", ");
    sqlQuery = `SELECT orgnr, orgnamn, gatuadress, postnummer, postort, lat, lon\nFROM bolag\nWHERE orgnr IN (${inList})`;
    lastAiBaseSql = "";
    runQuery(true);
  }

  function getKartaRows(rowIndices: number[]) {
    if (!result) return [];
    const ci = (col: string) => result!.columns.indexOf(col);
    return rowIndices.map(i => {
      const r = result!.rows[i];
      const n = (col: string) => { const v = r[ci(col)]; return (v !== null && v !== undefined && v !== "") ? Number(v) : null; };
      const s = (col: string) => { const v = r[ci(col)]; return (v !== null && v !== undefined && v !== "") ? String(v) : null; };
      return {
        orgnr: s("orgnr") ?? "",
        orgnamn: s("orgnamn") ?? s("orgnr") ?? "",
        lat: n("lat"), lon: n("lon"),
        postort_lat: n("postort_lat"), postort_lon: n("postort_lon"),
        postort: s("postort"), gatuadress: s("gatuadress"),
      };
    }).filter(b => (b.lat !== null && b.lon !== null) || (b.postort_lat !== null && b.postort_lon !== null));
  }
  let hoveredRow = $state<number | null>(null);

  const ROW_INDICATORS = [
    { key: "nettoomsattning", label: "Nyckeltal", icon: "📊" },
    { key: "webbadress", label: "Webb",      icon: "🌐" },
    { key: "email",      label: "E-post",    icon: "✉️" },
    { key: "telefon",    label: "Telefon",   icon: "📞" },
    { key: "lon",        label: "Karta",     icon: "📍" },
    { key: "har_kontakter", label: "Kontakter", icon: "📇" },
  ] as const;

  const hoveredIndicators = $derived.by(() => {
    if (hoveredRow === null || !result) return null;
    const row = result.rows[hoveredRow];
    if (!row) return null;
    return ROW_INDICATORS.map(ind => {
      const idx = result!.columns.indexOf(ind.key);
      const val = idx !== -1 ? row[idx] : null;
      return { ...ind, active: val !== null && val !== undefined && val !== "" };
    });
  });

  let visibleIndicators = $state(new Set(ROW_INDICATORS.map(i => i.key)));

  const hasColFilters = $derived(Object.values(colFilters).some(v => v !== ""));
  const allSelected = $derived(filteredRows.length > 0 && filteredRows.every(({i}) => selectedRows.has(i)));
  const someSelected = $derived(selectedRows.size > 0 && !allSelected);
  const pageAllSelected = $derived(pagedRows.length > 0 && pagedRows.every(({i}) => selectedRows.has(i)));
  const pageAnySelected = $derived(pagedRows.some(({i}) => selectedRows.has(i)));

  const filteredRows = $derived.by(() => {
    if (!result) return [];
    return result.rows.map((row, i) => ({ row, i })).filter(({ row, i }) => {
      if (excludedRows.has(i)) return false;
      for (const [col, filter] of Object.entries(colFilters)) {
        if (!filter) continue;
        const colIdx = result!.columns.indexOf(col);
        if (colIdx === -1) continue;
        const cell = row[colIdx];
        const val = cell === null || cell === undefined ? "" : String(cell).toLowerCase();
        if (!val.includes(filter.toLowerCase())) return false;
      }
      return true;
    });
  });
  const totalPages = $derived(Math.ceil(filteredRows.length / pageSize));
  const pagedRows = $derived(filteredRows.slice(currentPage * pageSize, (currentPage + 1) * pageSize));

  let sortKeys = $state<{ col: string; dir: "ASC" | "DESC" }[]>([]);


  function parseSqlParts(sql: string): { base: string; limit: string } {
    let s = sql.trim();
    let limit = "";
    const limitMatch = s.match(/(\s+LIMIT\s+\d+)\s*$/i);
    if (limitMatch) {
      limit = limitMatch[1].trim();
      s = s.slice(0, s.length - limitMatch[0].length).trim();
    }
    s = s.replace(/\s+ORDER\s+BY\s+[\s\S]+$/i, "").trim();
    return { base: s, limit };
  }

  function handleHeaderClick(col: string) {
    const idx = sortKeys.findIndex(k => k.col === col);
    if (idx === -1) {
      sortKeys = [...sortKeys, { col, dir: "ASC" }];
    } else if (sortKeys[idx].dir === "ASC") {
      sortKeys = sortKeys.map((k, i) => i === idx ? { ...k, dir: "DESC" } : k);
    } else {
      sortKeys = sortKeys.filter((_, i) => i !== idx);
    }
    const { base, limit } = parseSqlParts(sqlQuery);
    if (sortKeys.length === 0) {
      sqlQuery = limit ? `${base}\n${limit}` : base;
    } else {
      const orderBy = sortKeys.map(k => `"${k.col}" ${k.dir}`).join(", ");
      sqlQuery = `${base}\nORDER BY ${orderBy}${limit ? '\n' + limit : ''}`;
    }
    runQuery();
  }

  let lastClickedRow = $state<number | null>(null);
  let copiedFeedback = $state("");
  let copiedTimer: ReturnType<typeof setTimeout> | null = null;

  function flashCopied(val: string) {
    copiedFeedback = `Kopierade "${val.length > 30 ? val.slice(0, 30) + "…" : val}"`;
    if (copiedTimer) clearTimeout(copiedTimer);
    copiedTimer = setTimeout(() => { copiedFeedback = ""; }, 2000);
  }

  function onRowClick(e: MouseEvent, i: number) {
    if (e.shiftKey && lastClickedRow !== null) {
      const fromPos = filteredRows.findIndex(r => r.i === lastClickedRow);
      const toPos = filteredRows.findIndex(r => r.i === i);
      if (fromPos !== -1 && toPos !== -1) {
        const s = new Set(selectedRows);
        const start = Math.min(fromPos, toPos);
        const end = Math.max(fromPos, toPos);
        filteredRows.slice(start, end + 1).forEach(r => s.add(r.i));
        selectedRows = s;
      }
      return;
    }
    const s = new Set(selectedRows);
    if (s.has(i)) s.delete(i); else s.add(i);
    selectedRows = s;
    lastClickedRow = i;
  }

  function onCheckboxDown(e: MouseEvent, i: number) {
    e.preventDefault();
    if (e.shiftKey && lastClickedRow !== null) {
      const fromPos = filteredRows.findIndex(r => r.i === lastClickedRow);
      const toPos = filteredRows.findIndex(r => r.i === i);
      if (fromPos !== -1 && toPos !== -1) {
        const s = new Set(selectedRows);
        const start = Math.min(fromPos, toPos);
        const end = Math.max(fromPos, toPos);
        filteredRows.slice(start, end + 1).forEach(r => s.add(r.i));
        selectedRows = s;
      }
      return;
    }
    const s = new Set(selectedRows);
    dragAdding = !s.has(i);
    if (dragAdding) s.add(i); else s.delete(i);
    selectedRows = s;
    lastClickedRow = i;
    dragging = true;
  }

  function openContextMenu(e: MouseEvent, rowIdx: number, cellValue?: string) {
    e.preventDefault();
    let url: string | undefined;
    if (result) {
      const urlColIdx = result.columns.indexOf("webbadress");
      if (urlColIdx !== -1) {
        const raw = result.rows[rowIdx]?.[urlColIdx];
        if (raw) {
          url = String(raw);
          if (!/^https?:\/\//i.test(url)) url = "https://" + url;
        }
      }
    }
    contextMenu = { x: e.clientX, y: e.clientY, rowIdx, cellValue, url };
  }

  function getRowMeta(rowIdx: number): { orgnr: string; orgnamn: string } | null {
    if (!result) return null;
    const orgnrIdx = result.columns.indexOf("orgnr");
    const orgnamnIdx = result.columns.indexOf("orgnamn");
    if (orgnrIdx === -1) return null;
    const orgnr = result.rows[rowIdx]?.[orgnrIdx];
    const orgnamn = orgnamnIdx !== -1 ? result.rows[rowIdx]?.[orgnamnIdx] : null;
    if (!orgnr) return null;
    return { orgnr: String(orgnr), orgnamn: orgnamn ? String(orgnamn) : String(orgnr) };
  }

  const INDICATOR_TITLES: Record<string, string> = {
    nettoomsattning: "Visa nyckeltal",
    webbadress: "Öppna webbplats",
    email: "Kopiera e-post",
    telefon: "Kopiera telefon",
    lon: "Visa på karta",
    har_kontakter: "Scrapad kontaktdata",
  };

  function onIndicatorClick(key: string, i: number) {
    if (!result) return;
    const row = result.rows[i];
    const val = (col: string) => {
      const idx = result!.columns.indexOf(col);
      const v = idx !== -1 ? row[idx] : null;
      return v !== null && v !== undefined && v !== "" ? v : null;
    };
    switch (key) {
      case "nettoomsattning": {
        if (val("nettoomsattning") === null) return;
        const meta = getRowMeta(i);
        if (meta) nyckeltaPanel = meta;
        break;
      }
      case "webbadress": {
        const raw = val("webbadress");
        if (!raw) return;
        let url = String(raw);
        if (!/^https?:\/\//i.test(url)) url = "https://" + url;
        openUrl(url);
        break;
      }
      case "email":
      case "telefon": {
        const raw = val(key);
        if (!raw) return;
        navigator.clipboard.writeText(String(raw));
        flashCopied(String(raw));
        break;
      }
      case "lon": {
        const rows = getKartaRows([i]);
        if (rows.length > 0) kartaPanel = rows;
        break;
      }
      case "har_kontakter": {
        if (val("har_kontakter") === null) return;
        const meta = getRowMeta(i);
        if (meta) kontakterPanel = meta;
        break;
      }
    }
  }

  function deleteRow(i: number) {
    excludedRows = new Set([...excludedRows, i]);
    selectedRows = new Set([...selectedRows].filter(r => r !== i));
    currentPage = Math.min(currentPage, Math.max(0, totalPages - 1));
  }

  function deleteSelected() {
    const toDelete = filteredRows.filter(({ i }) => selectedRows.has(i)).map(({ i }) => i);
    excludedRows = new Set([...excludedRows, ...toDelete]);
    selectedRows = new Set();
    currentPage = 0;
  }

  function deleteUnselected() {
    const toExclude = filteredRows.filter(({ i }) => !selectedRows.has(i)).map(({ i }) => i);
    excludedRows = new Set([...excludedRows, ...toExclude]);
    currentPage = 0;
  }

  function restoreAll() {
    excludedRows = new Set();
    currentPage = 0;
  }

  function toCSV(rows: unknown[][], withHeader: boolean): string {
    function escapeCell(val: unknown): string {
      if (val === null || val === undefined) return "";
      const s = String(val);
      return s.includes(",") || s.includes('"') || s.includes("\n")
        ? `"${s.replace(/"/g, '""')}"`
        : s;
    }
    const lines: string[] = [];
    if (withHeader && result) lines.push(result.columns.map(escapeCell).join(","));
    for (const row of rows) lines.push(row.map(escapeCell).join(","));
    return lines.join("\n");
  }

  function copySelectedAsCSV(withHeader: boolean) {
    if (!result) return;
    const rows = filteredRows.filter(({ i }) => selectedRows.has(i)).map(({ row }) => row);
    navigator.clipboard.writeText(toCSV(rows, withHeader));
  }

  let exportPanel = $state<{ rows: unknown[][]; label: string } | null>(null);

  // CRM-hanterare — öppnas från högerklicksmenyns "CRM: Hantera...", se
  // CrmManager.svelte. Kön (flera markerade rader) hanteras INUTI
  // CrmManager — här skickar vi bara med startlistan.
  let crmManagerInitial = $state<{ orgnr: string; orgnamn: string }[] | null>(null);

  function openCrmManager(bolag: { orgnr: string; orgnamn: string }[]) {
    crmManagerInitial = bolag;
  }

  // Säck-dialog
  type SackItem = { id: number; namn: string; antal: number };
  let sackDialog = $state<"ny" | "befintlig" | null>(null);
  let sackNamn = $state("");
  let sackarList = $state<SackItem[]>([]);
  let sackBusy = $state(false);
  let sackError = $state("");
  let sackResult = $state<{ tillagda: number; ignorerade: number; duplikater: number } | null>(null);

  function getRowMailData(rowIdx: number): { orgnr: string; orgnamn: string; email: string; reklamsparr: string } | null {
    if (!result) return null;
    const orgnrIdx = result.columns.indexOf("orgnr");
    if (orgnrIdx === -1) return null;
    const orgnrVal = result.rows[rowIdx]?.[orgnrIdx];
    if (!orgnrVal) return null;
    const orgnamnIdx = result.columns.indexOf("orgnamn");
    const emailIdx = result.columns.indexOf("email");
    const reklamsparrIdx = result.columns.indexOf("reklamsparr");
    return {
      orgnr: String(orgnrVal),
      orgnamn: orgnamnIdx !== -1 && result.rows[rowIdx]?.[orgnamnIdx] ? String(result.rows[rowIdx][orgnamnIdx]) : String(orgnrVal),
      email: emailIdx !== -1 && result.rows[rowIdx]?.[emailIdx] ? String(result.rows[rowIdx][emailIdx]) : "",
      reklamsparr: reklamsparrIdx !== -1 && result.rows[rowIdx]?.[reklamsparrIdx] ? String(result.rows[rowIdx][reklamsparrIdx]) : "",
    };
  }

  function getSelectedMailData() {
    return [...selectedRows].map(i => getRowMailData(i)).filter((d): d is NonNullable<typeof d> => d !== null);
  }

  async function oppnaSackDialog(typ: "ny" | "befintlig") {
    sackNamn = "";
    sackResult = null;
    const harOrgnr = result !== null && result.columns.includes("orgnr");
    sackError = harOrgnr ? "" : "Frågan behöver innehålla kolumnen orgnr för att skapa brevsäck.";
    if (typ === "befintlig") {
      sackarList = await tauri<SackItem[]>("list_sackar");
    }
    sackDialog = typ;
  }

  async function skapaSackFranMarkerade() {
    const namn = sackNamn.trim();
    if (!namn) return;
    if (!result?.columns.includes("orgnr")) { sackError = "Frågan behöver innehålla kolumnen orgnr för att skapa brevsäck."; return; }
    sackBusy = true;
    sackError = "";
    sackResult = null;
    try {
      const alla = getSelectedMailData();
      const medEmail = alla.filter(d => d.email.trim() !== "");
      // Deduplicera på orgnr (ifall samma bolag förekommer flera gånger i resultatet)
      const seen = new Set<string>();
      const unika = medEmail.filter(d => { if (seen.has(d.orgnr)) return false; seen.add(d.orgnr); return true; });
      const id = await tauri<number>("create_sack", { namn });
      for (const d of unika) {
        await invoke("add_bolag_to_sack", { sackId: id, orgnr: d.orgnr, orgnamn: d.orgnamn, email: d.email, reklamsparr: d.reklamsparr });
      }
      sackResult = { tillagda: unika.length, ignorerade: alla.length - medEmail.length, duplikater: medEmail.length - unika.length };
      sackNamn = "";
    } catch (e) {
      sackError = String(e);
    } finally {
      sackBusy = false;
    }
  }

  async function laggTillISack(sackId: number) {
    sackBusy = true;
    sackError = "";
    sackResult = null;
    try {
      const alla = getSelectedMailData();
      const medEmail = alla.filter(d => d.email.trim() !== "");
      // Hämta befintliga orgnr i säcken för dubblettcheck
      const befintliga = await tauri<{ orgnr: string }[]>("list_sack_bolag", { sackId });
      const befintligaSet = new Set(befintliga.map(b => b.orgnr));
      const seen = new Set<string>();
      const nya = medEmail.filter(d => {
        if (befintligaSet.has(d.orgnr) || seen.has(d.orgnr)) return false;
        seen.add(d.orgnr);
        return true;
      });
      for (const d of nya) {
        await invoke("add_bolag_to_sack", { sackId, orgnr: d.orgnr, orgnamn: d.orgnamn, email: d.email, reklamsparr: d.reklamsparr });
      }
      sackResult = { tillagda: nya.length, ignorerade: alla.length - medEmail.length, duplikater: medEmail.length - nya.length };
    } catch (e) {
      sackError = String(e);
    } finally {
      sackBusy = false;
    }
  }

  function fixSql(sql: string): string {
    // ILIKE doesn't exist in SQLite
    let fixed = sql.replace(/(\w+)\s+ILIKE\s+('[^']*')/gi, "LOWER($1) LIKE LOWER($2)");
    // Normalize all postort comparisons to ulow() which handles Swedish chars correctly
    fixed = fixed.replace(/LOWER\s*\(\s*postort\s*\)\s+LIKE\s+LOWER\s*\(\s*'([^']*)'\s*\)/gi,
      (_, term) => `ulow(postort) LIKE '${term.toLowerCase()}'`);
    fixed = fixed.replace(/postort\s*=\s*'([^']*)'/gi,
      (_, term) => `ulow(postort) LIKE '%${term.toLowerCase()}%'`);
    fixed = fixed.replace(/postort\s+LIKE\s+'([^']*)'/gi,
      (_, term) => `ulow(postort) LIKE '${term.toLowerCase()}'`);
    return fixed;
  }

  // SQLite/SQL-nyckelord, funktioner och vanliga icke-kolumn-identifierare som
  // ALDRIG ska behandlas som ett (eventuellt felstavat) kolumnnamn.
  const SQL_RESERVED_WORDS = new Set([
    "select", "from", "where", "and", "or", "not", "null", "is", "in", "like",
    "between", "order", "by", "group", "having", "limit", "offset", "join",
    "inner", "left", "right", "outer", "on", "as", "distinct", "asc", "desc",
    "count", "sum", "avg", "min", "max", "coalesce", "cast", "case", "when",
    "then", "else", "end", "exists", "union", "all", "with", "pragma",
    "table_info", "ulow", "lower", "upper", "random", "date", "now", "true",
    "false", "integer", "text", "real", "blob", "collate", "glob",
  ]);

  // Enkelt Levenshtein-avstånd — tillräckligt för korta kolumnnamn (bara
  // bokstäver/siffror/_), ingen anledning till en tyngre biblioteksberoende.
  function levenshtein(a: string, b: string): number {
    const m = a.length, n = b.length;
    if (m === 0) return n;
    if (n === 0) return m;
    const prev = new Array(n + 1);
    const curr = new Array(n + 1);
    for (let j = 0; j <= n; j++) prev[j] = j;
    for (let i = 1; i <= m; i++) {
      curr[0] = i;
      for (let j = 1; j <= n; j++) {
        const cost = a[i - 1] === b[j - 1] ? 0 : 1;
        curr[j] = Math.min(curr[j - 1] + 1, prev[j] + 1, prev[j - 1] + cost);
      }
      for (let j = 0; j <= n; j++) prev[j] = curr[j];
    }
    return prev[n];
  }

  // Fångar AI-genererade kolumnnamn som inte finns i schemat (modellen "hittar
  // på" eller felstavar — vanligast på svenska å/ä/ö-ord, t.ex. "sateslan"
  // istf "sateslän") och byter ut mot närmaste riktiga kolumnnamn INNAN
  // frågan når SQLite. Utan detta skickas ett rått "no such column"-fel
  // vidare, och frågar man AI:n varför i chatten kan den gissa fel orsak
  // (t.ex. skylla på teckenkodning) istället för att inse sitt eget stavfel.
  // Returnerar den (ev. rättade) SQL:en samt en lista över gjorda rättningar
  // för att kunna visa en diskret notis i UI:t.
  function fixUnknownColumns(sql: string, schema: Record<string, string[]>): { sql: string; corrections: string[] } {
    const allColumns = new Set<string>();
    for (const cols of Object.values(schema)) {
      for (const c of cols) allColumns.add(c);
    }
    if (allColumns.size === 0) return { sql, corrections: [] };

    // Samla tabell-alias (FROM bolag b / JOIN arsredovisningar AS ar) och
    // resultat-alias (COUNT(*) AS antal) — dessa är giltiga identifierare
    // som ALDRIG ska tolkas som kolumnnamn, oavsett hur korta/konstiga de
    // råkar vara (korta alias som "b"/"c"/"ar" ligger annars ofta inom
    // Levenshtein-tröskeln för en riktig kolumn och skulle bytas ut fel).
    const declaredAliases = new Set<string>();
    const aliasRe = /\b(?:FROM|JOIN)\s+[a-zA-Z_][a-zA-Z0-9_]*\s+(?:AS\s+)?([a-zA-Z_][a-zA-Z0-9_]*)\b|\bAS\s+([a-zA-Z_][a-zA-Z0-9_]*)\b/gi;
    let aliasMatch;
    while ((aliasMatch = aliasRe.exec(sql)) !== null) {
      const name = aliasMatch[1] || aliasMatch[2];
      if (name && !SQL_RESERVED_WORDS.has(name.toLowerCase())) declaredAliases.add(name);
    }

    const corrections: string[] = [];
    // Matchar identifierare som INTE redan är en citerad sträng ('...') eller
    // dubbelciterad kolumn ("..."), och som inte direkt följs av '(' (ett
    // funktionsanrop som ulow(...)/COUNT(...)) eller '.' (ett tabellalias
    // framför en kolumn, t.ex. "b" i "b.orgnr" — "orgnr" valideras separat).
    const identifierRe = /'[^']*'|"[^"]*"|\b([a-zA-ZåäöÅÄÖ_][a-zA-Z0-9åäöÅÄÖ_]*)\b(?!\s*[(.])/g;
    const fixed = sql.replace(identifierRe, (match, ident: string | undefined, offset: number) => {
      if (!ident) return match; // var en citerad sträng — rör den inte
      // Kolumnnamn direkt efter "AS " (SELECT ... AS alias) är ett NYTT namn
      // användaren/AI:n hittat på för resultatet — inte en referens till en
      // befintlig kolumn, ska aldrig "rättas".
      if (/\bAS\s*$/i.test(sql.slice(0, offset))) return match;
      if (declaredAliases.has(ident)) return match;
      const lower = ident.toLowerCase();
      if (SQL_RESERVED_WORDS.has(lower)) return match;
      if (allColumns.has(ident)) return match;
      // Rena tabellnamn (bolag, arsredovisningar, crm_bolag, sqlite_master) är
      // giltiga identifierare men finns inte i kolumn-listan — lämna orört.
      if (Object.keys(schema).includes(ident) || ident === "sqlite_master") return match;
      // Rent numeriskt (t.ex. radvärden som råkar matcha \w+) — inte ett kolumnnamn.
      if (/^\d+$/.test(ident)) return match;
      // Korta identifierare (<4 tecken) är oftast outtalade alias vi missat
      // att fånga ovan — för riskabelt att gissa-rätta, hoppa över.
      if (ident.length < 4) return match;

      // Hitta närmaste riktiga kolumnnamn (case-insensitive jämförelse,
      // men vi returnerar schemats EXAKTA stavning/case).
      let best: string | null = null;
      let bestDist = Infinity;
      for (const col of allColumns) {
        const dist = levenshtein(lower, col.toLowerCase());
        if (dist < bestDist) { bestDist = dist; best = col; }
      }
      // Bara auto-rätta vid litet avstånd relativt ordets längd — annars
      // riskerar vi att byta ut ett ord som faktiskt INTE var tänkt som
      // kolumnnamn (t.ex. ett alias eller en SQL-konstruktion vi missat).
      const threshold = Math.max(1, Math.floor(ident.length * 0.25));
      if (best && bestDist > 0 && bestDist <= threshold) {
        corrections.push(`${ident} → ${best}`);
        return best;
      }
      return match; // ingen rimlig träff (eller redan exakt rätt) — lämna orört
    });
    return { sql: fixed, corrections };
  }

  function extractSqlFromText(text: string): string {
    // Try ```sql ... ``` block first
    const fenced = text.match(/```sql\s*([\s\S]*?)```/i);
    if (fenced) return fenced[1].trim();
    // Try plain ``` ... ``` block
    const plain = text.match(/```\s*(SELECT|WITH|PRAGMA|INSERT|UPDATE|DELETE)[\s\S]*?```/i);
    if (plain) return plain[0].replace(/^```\w*\s*/i, "").replace(/```$/, "").trim();
    // Try inline `...` containing SQL
    const inline = text.match(/`((?:SELECT|WITH|PRAGMA|INSERT|UPDATE|DELETE)[\s\S]*?)`/i);
    if (inline) return inline[1].trim();
    // Try a line starting with a SQL keyword — stop at first blank line to avoid grabbing trailing prose
    const lines = text.split("\n");
    const start = lines.findIndex(l => /^\s*(SELECT|WITH|PRAGMA|INSERT|UPDATE|DELETE)\b/i.test(l));
    if (start !== -1) {
      const end = lines.findIndex((l, i) => i > start && l.trim() === "");
      return lines.slice(start, end === -1 ? undefined : end).join("\n").trim();
    }
    return "";
  }

  // Delar upp ett AI-svar i textbitar och körbara block i den ordning de förekommer.
  // ```sok = en textfras att skriva i sökfältet, körs via samma väg som en manuell
  // sökning (runAiQuery) — får en "Kör sökning"-knapp.
  // ```sql = SQL endast för visning/kopiering till SQL-editorn — INGEN körknapp,
  // eftersom AI:n annars kan hitta på SQL utan att den faktiskt validerats.
  type AnswerSegment =
    | { type: "text"; content: string }
    | { type: "sok"; query: string }
    | { type: "sql"; sql: string };
  function splitAnswerIntoSegments(text: string): AnswerSegment[] {
    const segments: AnswerSegment[] = [];
    const re = /```(sok|sql)\s*([\s\S]*?)```/gi;
    let lastIndex = 0;
    let match: RegExpExecArray | null;
    while ((match = re.exec(text)) !== null) {
      const before = text.slice(lastIndex, match.index);
      if (before.trim()) segments.push({ type: "text", content: before.trim() });
      const kind = match[1].toLowerCase();
      const body = match[2].trim();
      if (body) {
        if (kind === "sok") segments.push({ type: "sok", query: body });
        else segments.push({ type: "sql", sql: body });
      }
      lastIndex = match.index + match[0].length;
    }
    const rest = text.slice(lastIndex);
    if (rest.trim()) segments.push({ type: "text", content: rest.trim() });
    return segments.length > 0 ? segments : [{ type: "text", content: text.trim() }];
  }

  function looksLikeSql(text: string): boolean {
    const t = text.trimStart().toUpperCase();
    return /^(SELECT|INSERT|UPDATE|DELETE|WITH|PRAGMA|CREATE|DROP|ALTER|EXPLAIN|ATTACH|DETACH|BEGIN|COMMIT|ROLLBACK)[\s(]/.test(t);
  }

  function isSelectSql(text: string): boolean {
    const t = text.trimStart().toUpperCase();
    return /^(SELECT|WITH|PRAGMA|EXPLAIN)[\s(]/.test(t);
  }

  async function callAi(prompt: string): Promise<string> {
    if (debug.ai) debug.log(`→ Claude\n${prompt}`);
    const result = await tauri<string>("query_claude", { apiKey: "", model: "", prompt });
    if (debug.ai) debug.log(`← Claude\n${result}`);
    incrementPendingAiCalls();
    return result;
  }

  async function runAiQuery() {
    if (!aiQuery.trim()) return;
    aiRunning = true;
    aiError = "";
    aiColumnCorrection = "";
    aiInfo = "";
    aiInfoSql = "";
    try {
      const schema = await tauri<Record<string, string[]>>("get_schema", { dbPath });
      if (aiMode === "chat") {
        if (aiQuery.trim().toLowerCase() === "hjälp") {
          const ts = new Date().toLocaleTimeString("sv-SE", { hour: "2-digit", minute: "2-digit" });
          chatMessages = [{ question: "hjälp", answer: APP_HELP_TEXT, ts }, ...chatMessages];
          aiQuery = "";
          aiRunning = false;
          setTimeout(() => { aiInput?.focus(); }, 0);
          return;
        }
        const history = [...chatMessages].reverse();
        const raw = await callAi(buildChatPrompt(schema, aiQuery, aiExpl, sqlQuery, history, showSqlEditor));
        const answer = raw.trim();
        const question = aiQuery;
        const ts = new Date().toLocaleTimeString("sv-SE", { hour: "2-digit", minute: "2-digit" });
        chatMessages = [{ question, answer, ts }, ...chatMessages];
        aiQuery = "";
        setTimeout(() => { aiInput?.focus(); }, 0);
      } else {
        const promptFn = buildSmartPrompt;
        const sniMatches = matchSniSynonyms(aiQuery, sniSynonyms);
        const sniHint = buildSniHint(sniMatches);
        if (debug.ai) {
          if (sniMatches.length > 0) {
            debug.log(`SNI-synonymmatchning: "${aiQuery}" → ${sniMatches.length} kandidat(er)\n${sniHint.trim()}`);
          } else {
            debug.log(`SNI-synonymmatchning: "${aiQuery}" → inga kandidater hittades`);
          }
        }
        const raw = await callAi(promptFn(schema, aiQuery, aiExpl, aiLimit, sniHint));
        const rawTrimmed = raw.trim();
        let candidate = rawTrimmed.replace(/^```sql\n?/i, "").replace(/```$/, "").trim();
        if (!looksLikeSql(candidate)) {
          candidate = extractSqlFromText(rawTrimmed) || candidate;
        }
        const cleaned = fixSql(candidate).replace(/;+\s*$/, "").trim();
        if (!looksLikeSql(cleaned)) {
          aiError = "AI returnerade inte giltig SQL. Försök igen eller byt till chat-läge.";
        } else if (!isSelectSql(cleaned)) {
          aiError = "AI försökte ändra databasen — det är inte tillåtet. Försök igen.";
        } else {
          // Fångar ev. felstavade/påhittade kolumnnamn (t.ex. "sateslan" istf
          // "sateslän") INNAN frågan når SQLite — se fixUnknownColumns ovan.
          const { sql: columnFixed, corrections } = fixUnknownColumns(cleaned, schema);
          aiColumnCorrection = corrections.length > 0
            ? `AI skrev ${corrections.length === 1 ? "kolumnen" : "kolumnerna"} ${corrections.join(", ")} — rättat automatiskt.`
            : "";
          // AI:n instrueras (se aiPrompt.ts) att skriva en egen LIMIT i SQL:en
          // om användaren angav ett antal i frågetexten (t.ex. "50 bolag").
          // Läs ut den INNAN vi stryker LIMIT/OFFSET, annars skrivs den alltid
          // över av Antal-fältet (aiLimit) — tvärtemot vad tipstexten lovar.
          const limitMatch = columnFixed.match(/\s+LIMIT\s+(\d+)(?:\s+OFFSET\s+\d+)?\s*$/i);
          const effectiveLimit = limitMatch ? parseInt(limitMatch[1], 10) : aiLimit;
          const baseSql = columnFixed.replace(/\s+LIMIT\s+\d+(\s+OFFSET\s+\d+)?\s*$/i, '').trim();
          const withLan = applySniFilter(applyLanFilter(baseSql));
          sqlQuery = withLan + `\nLIMIT ${effectiveLimit}${aiOffset > 0 ? ' OFFSET ' + aiOffset : ''}`;
          if (limitMatch && effectiveLimit !== aiLimit) {
            aiLimit = effectiveLimit;
          }
          // Spara basfrågan (utan länfilter/LIMIT) så ett senare länval/Start/
          // Antal kan köras om mot EXAKT samma sökning utan att fråga AI:n
          // igen. lastAppliedParamsKey speglar värdena som faktiskt gäller nu
          // (effectiveLimit, inte aiLimit — de kan skilja sig se ovan) så att
          // ett efterföljande blur utan ändring inte kör om i onödan.
          lastAiBaseSql = baseSql;
          lastAppliedParamsKey = `${[...selectedLan].sort().join(",")}|${[...selectedSni].sort().join(",")}|${aiOffset}|${effectiveLimit}`;
          addToAiHistory(aiQuery);
          runQuery(true);
          quickSaveActive = true;
          quickSaveKey++;
        }
      }
    } catch (e) {
      aiError = String(e);
    } finally {
      aiRunning = false;
    }
  }

  async function runSokSuggestion(query: string) {
    switchMode('sql');
    aiQuery = query;
    await runAiQuery();
  }

  async function runQuery(resetSort = false) {
    if (!sqlQuery.trim() || !dbPath) return;
    running = true;
    error = "";
    result = null;
    currentPage = 0;
    selectedRows = new Set();
    excludedRows = new Set();
    lastClickedRow = null;
    if (resetSort) sortKeys = [];
    colFilters = {};
    hiddenCols = new Set();
    modeShownOverride = new Set();
    try {
      result = await tauri<{ columns: string[]; rows: unknown[][]; truncated: boolean }>(
        "query_db",
        { dbPath, sql: sqlQuery }
      );
      addToHistory(sqlQuery);
    } catch (e) {
      error = String(e);
    } finally {
      running = false;
    }
  }

  $effect(() => {
    const items: MenuItem[] = [];
    const sel = [...selectedRows];

    // Nyckeltal – kräver exakt 1 markerad rad med nettoomsattning
    if (sel.length === 1 && result) {
      const meta = getRowMeta(sel[0]);
      const nettoIdx = result.columns.indexOf("nettoomsattning");
      const hasAr = nettoIdx !== -1 && result.rows[sel[0]]?.[nettoIdx] != null && result.rows[sel[0]]?.[nettoIdx] !== "";
      const name = meta ? (meta.orgnamn.length > 30 ? meta.orgnamn.slice(0, 30) + "…" : meta.orgnamn) : "";
      items.push(hasAr && meta
        ? { label: `Visa nyckeltal: ${name}`, action: () => { nyckeltaPanel = meta; } }
        : { label: "Visa nyckeltal", action: () => {}, disabled: true });
    } else {
      items.push({ label: "Visa nyckeltal", action: () => {}, disabled: true });
    }

    // Webbplats – kräver exakt 1 markerad rad med webbadress
    if (sel.length === 1 && result) {
      const urlColIdx = result.columns.indexOf("webbadress");
      const raw = urlColIdx !== -1 ? result.rows[sel[0]]?.[urlColIdx] : null;
      let url = raw ? String(raw) : null;
      if (url && !/^https?:\/\//i.test(url)) url = "https://" + url;
      items.push(url
        ? { label: "Öppna webbplats", action: () => openUrl(url!) }
        : { label: "Öppna webbplats", action: () => {}, disabled: true });
    } else {
      items.push({ label: "Öppna webbplats", action: () => {}, disabled: true });
    }

    items.push({ separator: true });

    items.push({
      label: `Exportera markerade (${selectedRows.size})`,
      action: () => { exportPanel = { rows: filteredRows.filter(({ i }) => selectedRows.has(i)).map(({ row }) => row), label: "markerade rader" }; },
      disabled: selectedRows.size === 0,
    });
    items.push({
      label: `Exportera alla i listan (${filteredRows.length})`,
      action: () => { exportPanel = { rows: filteredRows.map(({ row }) => row), label: "alla rader" }; },
      disabled: filteredRows.length === 0,
    });

    items.push({ separator: true });

    items.push({
      label: "Kopiera markerade som CSV (med header)",
      action: () => copySelectedAsCSV(true),
      disabled: selectedRows.size === 0,
    });
    items.push({
      label: "Kopiera markerade som CSV (utan header)",
      action: () => copySelectedAsCSV(false),
      disabled: selectedRows.size === 0,
    });
    items.push({
      label: `Markera alla (${filteredRows.length})`,
      action: () => { selectedRows = new Set(filteredRows.map(r => r.i)); },
      disabled: allSelected,
    });
    items.push({
      label: "Avmarkera alla",
      action: () => { selectedRows = new Set(); },
      disabled: selectedRows.size === 0,
    });

    items.push({ separator: true });

    items.push({
      label: `Ta bort markerade (${selectedRows.size})`,
      action: deleteSelected,
      disabled: selectedRows.size === 0,
    });
    items.push({
      label: "Ta bort omarkerade",
      action: deleteUnselected,
      disabled: selectedRows.size === 0,
    });

    items.push({ separator: true });

    items.push({
      label: `Återställ alla (${excludedRows.size} dolda)`,
      action: restoreAll,
      disabled: excludedRows.size === 0,
    });

    actionMenuItems = items;

    mailMenuItems = [
      {
        label: selectedRows.size > 0 ? `Skapa brevsäck från markerade (${selectedRows.size})` : "Skapa brevsäck från markerade",
        action: () => oppnaSackDialog("ny"),
        disabled: selectedRows.size === 0,
      },
      {
        label: "Lägg till i brevsäck",
        action: () => oppnaSackDialog("befintlig"),
        disabled: selectedRows.size === 0,
      },
    ];

    const kartaRowIndices = sel.length > 0 ? sel : (result ? result.rows.map((_, i) => i) : []);
    const kartaRows = getKartaRows(kartaRowIndices);
    const kartaLabel = sel.length > 1 ? `Visa ${sel.length} markerade på karta` : "Visa på karta";
    kartaMenuItems = [
      { label: "Kartsökning", action: () => { kartaSearch = true; }, disabled: !dbPath },
      { separator: true },
      kartaRows.length > 0
        ? { label: kartaLabel, action: () => { kartaPanel = kartaRows; } }
        : { label: "Visa på karta", action: () => {}, disabled: true },
    ];
  });

</script>

<svelte:window
  onmouseup={() => dragging = false}
  onkeydown={(e) => {
    if (e.key === " " && modKey(e)) { e.preventDefault(); switchMode(aiMode === 'sql' ? 'chat' : 'sql'); }
    if (e.key !== "Escape") return;
    if (lanDropdownOpen) { closeLanDropdown(); return; }
    if (sniDropdownOpen) { closeSniDropdown(); return; }
    if (contextMenu) { contextMenu = null; return; }
    if (showSchema) { showSchema = false; return; }
    if (showHistory) { showHistory = false; return; }
    if (showSnippets) { showSnippets = false; return; }
  }}
/>

<!-- SearchArea fyller återstående höjd i föräldern -->
<div class="flex-1 flex flex-col min-h-0">

  <!-- Sök-input (döljs när result finns och musen är nere) -->
  <div class="shrink-0" style="display:grid; grid-template-rows:{searchVisible ? '1fr' : '0fr'}; transition:grid-template-rows 0.3s ease"
    onmouseenter={() => searchVisible = true}>
    <div class="overflow-hidden">
    <!-- AI-fält -->
    <div class="px-3 pt-12 pb-5">
      <div class="flex items-center gap-2">
        <!-- Vänster: historik (SQL-läge) / tom (chat-läge) — fast höjd för stabil layout.
             Ingen fast pr-X-kompensation behövs längre — Kompakt-knappen är
             nu en riktig flex-cell (se mitten-raden nedan) istället för
             position:absolute, så flexbox reserverar dess verkliga bredd
             automatiskt och historik-kolumnen (flex-1) krymper runt den
             exakt, vid vilken fönsterbredd som helst. mask-image tonar
             texten innan högerkanten som extra skydd. -->
        <div class="flex-1 min-w-0 flex flex-col gap-0.5 h-[104px]"
          style="-webkit-mask-image: linear-gradient(to right, black 0%, black 80%, transparent 100%); mask-image: linear-gradient(to right, black 0%, black 80%, transparent 100%)">
          {#if aiMode === 'sql' && aiQueryHistory.length > 0}
            <p class="text-[9px] uppercase tracking-wide text-zinc-600 shrink-0 select-none">Historik</p>
          {/if}
          <div class="flex-1 min-w-0 flex flex-col gap-0.5 overflow-y-auto no-scrollbar" use:rowscroll={22} style="-webkit-mask-image: linear-gradient(to bottom, transparent 0%, black 20%, black 70%, transparent 100%); mask-image: linear-gradient(to bottom, transparent 0%, black 20%, black 70%, transparent 100%)">
            {#if aiMode === 'sql'}
            <div class="shrink-0 h-4"></div>
            {#each aiQueryHistory as q, idx}
              <div
                class="group flex items-center justify-between gap-1 min-w-0 cursor-pointer select-none"
                onclick={() => { aiQuery = q; runAiQuery(); }}
              >
                <span class="w-2 h-2 shrink-0 transition-all"
                  style="background:{aiHistoryColors[idx]}; box-shadow: 0 0 5px {aiHistoryColors[idx]}"></span>
                <span class="text-base text-zinc-500 group-hover:text-zinc-300 truncate transition-colors flex-1 min-w-0">{q}</span>
              </div>
            {/each}
            {/if}
          </div>
        </div>

        <!-- Mitten: textarea med mode-knappar ovan och snippets nedan.
             Kompakt-knappen är nu en RIKTIG flex-cell (shrink-0) i en egen
             rad tillsammans med textarean, istället för position:absolute
             som overlappade historik-kolumnen vid smala fönster (ingen
             fast -ml/-pr-kompensation behövs längre, se historik-kolumnen
             ovanför). Outer box har fast w-[44%], ingen negativ marginal —
             Sök/Hjälp-taben och spara/snippets-overlayen hänger kvar på
             outer boxen precis som förut (relative krävs kvar här eftersom
             ai-tab/overlayen är absolute mot DENNA box). -->
        <div class="relative w-[44%] group" onmouseenter={showNextTip}>
          <!-- Tab centrerad, smälter ihop med textareans kant -->
          <div class="ai-tab absolute left-1/2 -translate-x-1/2 z-10 rounded-t-md"
            class:ai-thinking={aiRunning || running}
            class:ai-focused={aiInputFocused}
            style="bottom: calc(100% + 2px); margin-bottom: -4px; padding: 2px 2px 0 2px;">
            <div class="flex items-center gap-0 bg-zinc-900 rounded-t-sm relative z-[1]">
              <HelpPoint number={4} text="Skriv vad du letar efter i vanlig text, t.ex. 'restauranger i Göteborg med email'. AI:n bygger sökningen åt dig." tooltipAlign="center" badgeInset={true} badgeClass="translate-x-2.5">
              <div class="relative group/tip">
                <button
                  onclick={() => switchMode('sql')}
                  class="text-xs font-medium transition-colors cursor-pointer px-3 py-1.5
                    {aiMode === 'sql' ? 'text-green-400' : 'text-zinc-500 hover:text-zinc-300'}"
                  style={aiMode === 'sql' ? 'text-shadow: 0 0 8px #00ff88' : ''}
                >Sök</button>
                <span class="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 px-2 py-1 text-xs rounded bg-zinc-800 border border-zinc-700 text-zinc-300 whitespace-nowrap opacity-0 group-hover/tip:opacity-100 transition-opacity delay-700 z-50">ctrl+space → växla mellan sök och chat läge</span>
              </div>
              </HelpPoint>
              <span class="text-zinc-700 text-xs select-none">|</span>
              <HelpPoint number={5} text="Växla hit för att prata med AI:n om din sökning eller databasen — eller fråga om hjälp direkt." tooltipAlign="center" badgeInset={true} badgeClass="translate-x-2.5">
              <div class="relative group/tip">
                <button
                  onclick={() => switchMode('chat')}
                  class="text-xs font-medium transition-colors cursor-pointer px-3 py-1.5
                    {aiMode === 'chat' ? 'text-green-400' : 'text-zinc-500 hover:text-zinc-300'}"
                  style={aiMode === 'chat' ? 'text-shadow: 0 0 8px #00ff88' : ''}
                >Hjälp</button>
                <span class="pointer-events-none absolute top-full left-1/2 -translate-x-1/2 mt-1.5 px-2 py-1 text-xs rounded bg-zinc-800 border border-zinc-700 text-zinc-300 whitespace-nowrap opacity-0 group-hover/tip:opacity-100 transition-opacity delay-700 z-50">ctrl+space → växla mellan sök och chat läge</span>
              </div>
              </HelpPoint>
            </div>
          </div>
          <!-- Rad: Kompakt-knapp (flex-cell, shrink-0) + textarea (flex-1).
               items-center (inte items-stretch) så knappen behåller sin
               naturliga, kompakta höjd istället för att sträckas till
               textareans fulla höjd. -->
          <div class="relative flex items-center gap-0">
            <!-- Kolumnläge: Kompakt/Standard/Alla — riktig flex-cell nu (inte
                 position:absolute) så flexbox reserverar dess verkliga
                 bredd och historik-kolumnen krymper runt den automatiskt.
                 Fast width (4.5rem, rymmer "Standard" — längsta etiketten)
                 så knappen INTE byter bredd när man växlar läge, vilket
                 annars knuffade in/ut AI-sökfältets vänsterkant vid varje
                 klick. rounded-l-sm (platt höger hörn) + gap-0 så knappen
                 ligger dikt mot sökfältets vänsterkant, inget mellanrum. -->
            <HelpPoint number={8} text="Styr hur många kolumner som visas i resultattabellen. Kompakt visar bara det viktigaste, Alla visar samtliga kolumner." tooltipAlign="right" badgeCorner="tl" badgeInset={true} class="group/tip relative shrink-0 flex items-center {aiRunning || running ? 'invisible' : ''}" badgeClass="-translate-x-1 -translate-y-2.5">
              <button
                onclick={cycleColumnMode}
                class="column-mode-tab rounded-l-sm px-3 py-1.5 text-xs font-medium whitespace-nowrap transition-colors cursor-pointer text-center {COLUMN_MODE_TEXT_CLASS[columnMode]}"
                style="width: 4.5rem; {COLUMN_MODE_TEXT_GLOW[columnMode]}"
              >{COLUMN_MODE_LABELS[columnMode]}</button>
              <span class="pointer-events-none absolute right-full top-1/2 -translate-y-1/2 mr-1.5 px-2 py-1 text-xs rounded bg-zinc-800 border border-zinc-700 text-zinc-300 w-56 whitespace-normal opacity-0 group-hover/tip:opacity-100 transition-opacity delay-700 z-50">
                {COLUMN_MODE_DESC[columnMode]}. Klicka för att växla läge.
              </span>
            </HelpPoint>
            <div class="ai-glow-wrapper flex-1 min-w-0" class:ai-thinking={aiRunning || running}>
            <textarea
              bind:this={aiInput}
              bind:value={aiQuery}
              placeholder={aiReady ? (aiMode === 'chat' ? "Fråga om din sökning eller databasen..." : "Sök i företagsdatabasen med vanlig text...") : "AI ej konfigurerad — klicka för att konfigurera"}
              class="ai-glow-input w-full px-3 py-3 placeholder-zinc-600 focus:outline-none resize-none leading-relaxed text-[15px]"
              style="min-height: 64px; max-height: {AI_INPUT_MAX_H}px; transition: height 0.1s ease;"
              readonly={!aiReady || aiRunning}
              onfocus={() => { aiInputFocused = true; if (!aiReady) onOpenAiSettings(); }}
              onblur={() => { aiInputFocused = false; }}
              onkeydown={(e) => {
                if (e.key === "Tab") { e.preventDefault(); if (aiMode === 'chat' && latestSqlBtn) { latestSqlBtn.focus(); } else { offsetInput?.focus(); offsetInput?.select(); } return; }
                if (e.key === "Enter" && !e.shiftKey && aiReady && !aiRunning) { e.preventDefault(); runAiQuery(); }
              }}
              oninput={(e) => { if (!(e.target as HTMLTextAreaElement).value) aiInfo = ""; quickSaveActive = false; resizeAiInput(); }}
            ></textarea>
            </div>
          </div>
          <!-- Center: snabbspara (efter AI-sökning), annars snippets-toggle -->
          {#if !showSqlEditor && aiMode !== 'chat'}
            <div class="absolute top-full left-0 right-0 z-10" style="height:0; overflow:visible;">
              {#if quickSaveActive && !aiRunning && !running}
                {#key quickSaveKey}
                  <button
                    bind:this={quickSaveAnchorEl}
                    onclick={openQuickSave}
                    title="Spara sökning"
                    class="absolute cursor-pointer select-none transition-colors flex items-center gap-1 px-2.5 py-0.5 text-xs rounded-full border save-fade-in
                      {quickSaveDone ? 'text-green-400 save-blink-border' : 'border-zinc-700 bg-zinc-900 text-zinc-400 hover:text-white hover:border-zinc-500'}"
                    style="top:0; left:50%; transform:translateX(-50%) translateY(-50%);"
                  >
                    <svg xmlns="http://www.w3.org/2000/svg" width="12" height="12" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/></svg>
                    {quickSaveDone ? "Sparad!" : "Spara"}
                  </button>
                {/key}
              {:else}
                <button
                  onclick={() => { showSnippets = !showSnippets; blinkSnippet = false; }}
                  title={showSnippets ? "Dölj snippets" : "Visa snippets"}
                  class="absolute cursor-pointer select-none transition-colors px-3 py-1.5
                    {showSnippets ? 'text-zinc-400 hover:text-zinc-300' : blinkSnippet ? 'text-orange-400' : 'text-zinc-600 hover:text-zinc-400'}"
                  style="top:0; left:50%; transform:translateX(-50%) translateY(-50%);"
                >
                  {#if showSnippets}
                    <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="currentColor" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/></svg>
                  {:else}
                    <svg xmlns="http://www.w3.org/2000/svg" width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M19 21l-7-5-7 5V5a2 2 0 0 1 2-2h10a2 2 0 0 1 2 2z"/></svg>
                  {/if}
                </button>
              {/if}
            </div>
          {/if}
        </div>

        <!-- Höger: offset + limit-väljare (bara i sök-läge) -->
        <div class="flex-1 flex flex-col items-start gap-1.5 pt-1 pl-2">
          {#if aiMode === 'sql'}
          <HelpPoint number={6} text="Styr hur många träffar du får och var i listan du börjar." class="relative flex flex-col gap-1.5" tooltipAlign="left" badgeCorner="tl" badgeInset={true} badgeClass="-translate-y-5" tooltipClass="-translate-y-10">
          <div class="flex items-center gap-2">
            <label
              class="flex items-center gap-1.5 text-xs text-zinc-600 hover:text-zinc-400 transition-colors"
              onmouseenter={startTipEnter}
              onmouseleave={startTipLeave}
            >
              <span class="w-7 shrink-0">Start</span>
              <div class="relative">
                <input
                  type="text"
                  value={aiOffset}
                  bind:this={offsetInput}
                  oninput={(e) => { const v = parseInt((e.target as HTMLInputElement).value); if (!isNaN(v) && v >= 0) aiOffset = v; }}
                  onclick={(e) => setTimeout(() => (e.target as HTMLInputElement).select(), 0)}
                  onfocus={startTipLeave}
                  onblur={() => reapplyAiQueryParams()}
                  onkeydown={(e) => {
                    if (e.key === 'Tab') { e.preventDefault(); limitInput?.focus(); limitInput?.select(); return; }
                    if (e.key === 'Enter') { e.preventDefault(); reapplyAiQueryParams(true); }
                  }}
                  class="w-14 bg-transparent border border-zinc-700 hover:border-zinc-500 rounded p-1.5 text-zinc-400 text-center focus:outline-none focus:border-zinc-400 transition-colors"
                />
                <span class="pointer-events-none absolute right-full -mr-1 top-1/2 -translate-y-full px-2 py-1 text-xs rounded bg-zinc-800 border border-zinc-700 text-zinc-300 whitespace-nowrap transition-opacity z-50 {startTipVisible ? 'opacity-100' : 'opacity-0'}">Hoppar över de första träffarna. Vill du se nästa omgång bolag (t.ex. träff 301–600) sätter du Start till 300.</span>
              </div>
            </label>

            <!-- Län-filter — till höger om Start, samma höjd som ett fält -->
            <button
              type="button"
              bind:this={lanTriggerEl}
              onclick={toggleLanDropdown}
              class="flex items-center gap-1.5 text-xs rounded border p-1.5 transition-colors cursor-pointer focus:outline-none
                {selectedLan.size > 0 ? 'border-amber-600 bg-amber-950/40 text-amber-300' : 'border-zinc-700 hover:border-zinc-500 text-zinc-400 hover:text-zinc-200'}"
            >
              <span>Län</span>
              {#if selectedLan.size > 0}
                <span class="flex items-center justify-center min-w-[15px] h-[15px] px-1 rounded-full bg-amber-600 text-[10px] font-medium text-white leading-none">{selectedLan.size}</span>
              {/if}
              <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" class="transition-transform {lanDropdownOpen ? 'rotate-180' : ''}"><path d="M6 9l6 6 6-6"/></svg>
            </button>

            <!-- SNI-filter — samma mönster/stil som Län-filtret -->
            <HelpPoint number={9} text="Filtrera exakt på SNI-bransch/kod — ett alternativ till AI:ns fritextgissning av bransch." class="relative" tooltipAlign="right" badgeCorner="tr" badgeInset={true}>
            <button
              type="button"
              bind:this={sniTriggerEl}
              onclick={toggleSniDropdown}
              title="Filtrera på SNI-bransch (exakt kodmatchning istället för AI:ns fritextgissning)"
              class="flex items-center gap-1.5 text-xs rounded border p-1.5 transition-colors cursor-pointer focus:outline-none
                {selectedSni.size > 0 ? 'border-amber-600 bg-amber-950/40 text-amber-300' : 'border-zinc-700 hover:border-zinc-500 text-zinc-400 hover:text-zinc-200'}"
            >
              <span>SNI</span>
              {#if selectedSni.size > 0}
                <span class="flex items-center justify-center min-w-[15px] h-[15px] px-1 rounded-full bg-amber-600 text-[10px] font-medium text-white leading-none">{selectedSni.size}</span>
              {/if}
              <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" class="transition-transform {sniDropdownOpen ? 'rotate-180' : ''}"><path d="M6 9l6 6 6-6"/></svg>
            </button>
            </HelpPoint>
          </div>
          <div class="flex items-center gap-2">
            <label
              class="flex items-center gap-1.5 text-xs text-zinc-600 hover:text-zinc-400 transition-colors"
              onmouseenter={antalTipEnter}
              onmouseleave={antalTipLeave}
            >
              <span class="w-7 shrink-0">Antal</span>
              <div class="relative">
                <input
                  type="text"
                  value={aiLimit}
                  bind:this={limitInput}
                  oninput={(e) => { const v = parseInt((e.target as HTMLInputElement).value); if (v > 0) aiLimit = v; }}
                  onclick={(e) => setTimeout(() => (e.target as HTMLInputElement).select(), 0)}
                  onfocus={antalTipLeave}
                  onblur={() => reapplyAiQueryParams()}
                  onkeydown={(e) => {
                    if (e.key === 'Tab') { e.preventDefault(); aiInput?.focus(); aiInput?.select(); return; }
                    if (e.key === 'Enter') { e.preventDefault(); reapplyAiQueryParams(true); }
                  }}
                  class="w-14 bg-transparent border border-zinc-700 hover:border-zinc-500 rounded p-1.5 text-zinc-400 text-center focus:outline-none focus:border-zinc-400 transition-colors"
                />
                <span class="pointer-events-none absolute right-full -mr-1 top-1/2 -translate-y-full px-2 py-1 text-xs rounded bg-zinc-800 border border-zinc-700 text-zinc-300 whitespace-nowrap transition-opacity z-50 {antalTipVisible ? 'opacity-100' : 'opacity-0'}">Hur många bolag sökningen hämtar åt gången. Standard är 300 — höj om du vill ha fler träffar i samma sökning.</span>
              </div>
            </label>

            <!-- Schema -->
            <HelpPoint number={7} text="Se alla kolumner/fält som går att söka på i databasen." tooltipAlign="right" badgeCorner="tr" badgeInset={true}>
            <button
              type="button"
              bind:this={schemaTriggerEl}
              onclick={() => { showSchema = !showSchema; showHistory = false; if (showSchema) positionSqlDropdown(schemaTriggerEl); }}
              class="flex items-center gap-1.5 text-xs rounded border p-1.5 transition-colors cursor-pointer focus:outline-none
                {showSchema ? 'border-zinc-500 bg-zinc-800 text-zinc-200' : 'border-zinc-700 hover:border-zinc-500 text-zinc-400 hover:text-zinc-200'}"
            >
              <span>Schema</span>
              <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round" class="transition-transform {showSchema ? 'rotate-180' : ''}"><path d="M6 9l6 6 6-6"/></svg>
            </button>
            </HelpPoint>
          </div>
          </HelpPoint>
          {/if}
        </div>
      </div>

      {#if !showSqlEditor && showSnippets}
        <div class="mt-2">
          <SnippetPanel
            currentSql={sqlQuery}
            onselect={(sql) => { sqlQuery = sql; lastAiBaseSql = ""; showSnippets = false; runQuery(true); }}
          />
        </div>
      {/if}
      <!-- Tips-raden speglar mitten-boxens w-[44%] utan negativ marginal,
           precis som sökraden ovanför. En osynlig (invisible) spegel-kopia
           av Kompakt-knappen tar exakt samma bredd (samma klasser/text) som
           den RIKTIGA knappen ovanför — så tipstexten börjar i linje med
           textarean, inte med boxens vänsterkant, utan att behöva mäta
           eller gissa ett pixelvärde. Uppdateras automatiskt om etiketten
           byter längd (Kompakt/Standard/Alla). -->
      <div class="flex items-center gap-2 mt-2">
        <div class="flex-1"></div>
        <div class="w-[44%] h-10 flex items-start justify-between gap-2 px-1">
          <span class="invisible shrink-0 rounded-l-sm px-3 py-1.5 text-xs font-medium whitespace-nowrap text-center" style="width: 4.5rem;" aria-hidden="true">{COLUMN_MODE_LABELS[columnMode]}</span>
          {#if tipsDismissed}
            <div class="flex-1"></div>
            <button
              onclick={enableTips}
              class="text-xs text-zinc-800 hover:text-zinc-500 transition-colors cursor-pointer"
            >Visa tips igen</button>
          {:else if tipIndex >= 0}
            <p class="text-sm text-zinc-500 line-clamp-2">💡 {AI_SEARCH_TIPS[tipIndex]}</p>
            <button
              onclick={dismissTips}
              title="Dölj tips"
              class="text-zinc-700 hover:text-zinc-400 text-xs shrink-0 cursor-pointer"
            >✕</button>
          {/if}
        </div>
        <div class="flex-1 pl-2"></div>
      </div>
      {#if aiError}
        <p class="text-xs text-red-400 mt-1">{aiError}</p>
      {/if}
      {#if aiColumnCorrection}
        <p class="text-xs text-amber-500/70 mt-1">{aiColumnCorrection}</p>
      {/if}
      {#if aiMode === 'sql' && aiInfo}
        <div class="relative mt-1 mb-3">
          <div class="rounded-lg border border-zinc-700 bg-zinc-900 px-3 py-2 max-h-48 overflow-y-auto">
            <p class="text-zinc-300 whitespace-pre-wrap leading-relaxed" style="font-size: var(--table-font-size, 12px)">{aiInfo}</p>
          </div>
          <div class="absolute -bottom-3 left-1/2 -translate-x-1/2 z-10 flex items-center gap-2">
            {#if aiInfoSql}
              <button
                onclick={() => { sqlQuery = fixSql(aiInfoSql); aiInfo = ""; aiInfoSql = ""; lastAiBaseSql = ""; runQuery(true); }}
                class="px-3 py-0.5 text-xs rounded-full border border-zinc-600 hover:border-emerald-500 bg-zinc-900 text-zinc-400 hover:text-emerald-400 transition-colors cursor-pointer select-none"
              >Kör AI:s förslag</button>
            {/if}
            <button
              onclick={() => { aiInfo = ""; aiInfoSql = ""; }}
              title="Stäng"
              class="px-3 py-0.5 text-xs rounded-full border border-zinc-700 hover:border-zinc-500 bg-zinc-900 text-zinc-500 hover:text-zinc-300 transition-colors cursor-pointer select-none"
            >▲</button>
          </div>
        </div>
      {/if}
    </div>

    <!-- SQL-fält (visas via Fönster-meny) -->
    {#if showSqlEditor && aiMode !== 'chat'}
    <div class="px-3 pt-2 pb-3 flex flex-col gap-2 border-t border-zinc-800">
      <div class="flex items-center gap-2">
        <span class="text-xs text-zinc-600 shrink-0">SQL</span>
        <div class="flex-1"></div>
        <div class="flex items-center gap-2">
          {#each ROW_INDICATORS as ind}
            {@const active = hoveredIndicators?.find(h => h.key === ind.key)?.active ?? false}
            <span class="relative group">
              <span
                class="text-sm transition-all duration-150 select-none cursor-default"
                class:opacity-10={!hoveredIndicators}
                class:opacity-15={hoveredIndicators && !active}
                class:opacity-100={active}
              >{ind.icon}</span>
              <span class="absolute bottom-full left-1/2 -translate-x-1/2 mb-1 px-1.5 py-0.5 text-xs rounded bg-zinc-800 text-zinc-300 whitespace-nowrap opacity-0 group-hover:opacity-100 pointer-events-none transition-opacity">{ind.label}</span>
            </span>
          {/each}
        </div>
      </div>
      <div class="relative">
        <SqlEditor
          bind:value={sqlQuery}
          {schema}
          onchange={(v) => { sqlQuery = v; lastAiBaseSql = ""; }}
          onrun={() => runQuery(true)}
        />
        <button
          onclick={() => { showSnippets = !showSnippets; showHistory = false; blinkSnippet = false; }}
          title={showSnippets ? "Dölj snippets" : "Visa snippets"}
          class="absolute -bottom-3 left-1/2 -translate-x-1/2 z-10 px-3 py-0.5 text-xs rounded-full border bg-zinc-900 text-zinc-500 hover:text-zinc-300 transition-colors cursor-pointer select-none focus:outline-none
            {blinkSnippet ? 'border-orange-500 snippet-blink' : 'border-zinc-700 hover:border-zinc-500'}"
        >{showSnippets ? "▲" : "▼"}</button>
      </div>
      {#if showSnippets}
        <div class="mt-1">
          <SnippetPanel
            currentSql={sqlQuery}
            onselect={(sql) => { sqlQuery = sql; lastAiBaseSql = ""; showSnippets = false; runQuery(true); }}
          />
        </div>
      {/if}
      <div class="relative flex items-center justify-between" bind:this={sqlToolbarEl}>
        <div class="flex items-center gap-3">
          <span class="text-xs text-zinc-600">{shortcutLabel("Ctrl+Enter")} för att köra</span>
          <button
            onclick={() => { showHistory = !showHistory; showSchema = false; if (showHistory) positionSqlDropdown(); }}
            class="text-xs transition-colors cursor-pointer select-none focus:outline-none rounded {showHistory ? 'text-zinc-200 hover:text-white' : 'text-zinc-600 hover:text-zinc-300'}"
          >{showHistory ? "Dölj historik" : "Historik"}</button>
          <button
            onclick={() => { showSqlEditor = false; showHistory = false; showSchema = false; }}
            title="Dölj SQL-editor"
            class="text-xs text-zinc-600 hover:text-zinc-300 transition-colors cursor-pointer select-none"
          >Dölj SQL-editor</button>
        </div>
        <button
          class="px-3 py-1.5 text-xs bg-white text-zinc-900 font-medium rounded-md hover:bg-zinc-200 transition-colors cursor-pointer disabled:opacity-40"
          disabled={!sqlQuery.trim() || running || !dbPath}
          onclick={() => runQuery(true)}
        >
          {running ? "Kör..." : "Kör"}
        </button>
      </div>
      {#if !dbPath}
        <p class="text-xs text-zinc-600">Ingen databas nedladdad ännu.</p>
      {/if}
    </div>
    {/if}
    </div>
  </div>


  {#if result && collapseSearch && !searchVisible}
    <div
      class="shrink-0 h-[20px] relative flex items-end justify-center group"
      onmouseenter={() => searchVisible = true}
    >
      <svg width="40" height="8" viewBox="0 0 40 8" fill="none" class="opacity-30 group-hover:opacity-60 transition-opacity">
        <path d="M2 0 L20 8 L38 0 Z" fill="currentColor" class="text-zinc-500" />
      </svg>
    </div>
  {/if}

  {#if aiMode === 'chat' && chatMessages.length > 0}
    <div class="flex-1 min-h-0 overflow-y-auto flex flex-col gap-4 px-3 pt-2 pb-4">
      {#each chatMessages as msg, i}
        {@const segments = splitAnswerIntoSegments(msg.answer)}
        <div class="flex flex-col gap-1.5">
          <p class="text-sm text-zinc-500 text-right pr-1 truncate"><span class="text-zinc-700 text-xs mr-1.5">{msg.ts}</span>{msg.question}</p>
          <div class="rounded-lg border bg-zinc-900 px-4 py-3 flex flex-col gap-2 {msg.corrected ? 'border-amber-900/60' : 'border-zinc-700'}">
            {#if msg.corrected}
              <p class="text-[11px] text-amber-700 -mb-1">↻ självkorrigerad</p>
            {/if}
            {#each segments as seg, segIdx}
              {#if seg.type === 'text'}
                <p class="text-[15px] text-zinc-300 whitespace-pre-wrap leading-relaxed">{seg.content}</p>
              {:else if seg.type === 'sok'}
                <div class="flex justify-center py-0.5">
                  {#if i === 0 && segments.slice(0, segIdx).every(s => s.type !== 'sok')}
                    <button
                      bind:this={latestSqlBtn}
                      onclick={() => runSokSuggestion(seg.query)}
                      class="px-3 py-0.5 text-xs rounded-full border border-transparent bg-zinc-900 text-emerald-400 hover:border-emerald-600 hover:text-emerald-300 focus:border-emerald-500 focus:outline-none transition-colors cursor-pointer select-none"
                    >Kör sökning</button>
                  {:else}
                    <button
                      onclick={() => runSokSuggestion(seg.query)}
                      class="px-3 py-0.5 text-xs rounded-full border border-transparent bg-zinc-900 text-emerald-400 hover:border-emerald-600 hover:text-emerald-300 focus:border-emerald-500 focus:outline-none transition-colors cursor-pointer select-none"
                    >Kör sökning</button>
                  {/if}
                </div>
              {:else}
                <pre class="text-xs font-mono text-zinc-400 bg-zinc-950 border border-zinc-800 rounded px-3 py-2 overflow-x-auto whitespace-pre">{seg.sql}</pre>
              {/if}
            {/each}
          </div>
        </div>
      {/each}
      <div class="flex justify-center">
        <button
          onclick={() => { chatMessages = []; }}
          class="text-xs text-zinc-600 hover:text-zinc-400 transition-colors cursor-pointer select-none"
        >Rensa konversation</button>
      </div>
    </div>
  {/if}

  <!-- Dashboard (visas när ingen sökning gjorts) -->
  {#if !result && !error && showDashboard && aiMode !== 'chat'}
    <DashboardPanel {dbPath} {dbVersion} />
  {/if}

  <!-- Resultat -->
  {#if aiMode !== 'chat' && error}
    <div class="px-4 py-3 text-sm text-red-400 font-mono">{error}</div>
  {:else if aiMode !== 'chat' && result}
    <div class="flex-1 flex flex-col min-h-0">

      {#if result.rows.length === 0}
        <p class="px-4 py-3 text-sm text-zinc-500">Inga rader.</p>
      {:else}
        <!-- Varning (fast, scrollar inte) -->
        {#if result.truncated}
          <p class="shrink-0 px-4 py-1.5 text-xs text-yellow-600 border-b border-zinc-800">
            Resultat avkortat till 50 000 rader — förfina din query med WHERE eller LIMIT.
          </p>
        {/if}

        <!-- Gömda kolumner — visar bara de första 3, resten bakom en "+N"-pill
             som expanderar vid hover (display:contents låter de dolda
             pillarna flyta in i samma flex-rad utan extra wrapper). -->
        {#if hiddenCols.size > 0 || modeHiddenCols.size > 0}
          {@const allHiddenCols = [
            ...[...hiddenCols].map(col => ({ col, manual: true })),
            ...[...modeHiddenCols].map(col => ({ col, manual: false })),
          ]}
          {@const restCount = allHiddenCols.length - 3}
          <div class="shrink-0 flex items-center gap-1 px-3 py-1 border-b border-zinc-800 flex-wrap group/hidden">
            <span class="text-xs text-zinc-600 mr-1">Gömda:</span>
            {#each allHiddenCols.slice(0, 3) as item (item.col)}
              {#if item.manual}
                <button
                  onclick={() => { hiddenCols = new Set([...hiddenCols].filter(c => c !== item.col)); }}
                  class="px-1.5 py-0.5 text-xs rounded border border-zinc-700 bg-zinc-800/60 text-zinc-400 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                  title="Visa kolumn"
                >{item.col}</button>
              {:else}
                <button
                  onclick={() => { modeShownOverride = new Set([...modeShownOverride, item.col]); }}
                  class="px-1.5 py-0.5 text-xs rounded border border-dashed border-zinc-700 bg-zinc-800/60 text-zinc-500 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                  title="Visa kolumn (gömd av kolumnläget {COLUMN_MODE_LABELS[columnMode]})"
                >{item.col}</button>
              {/if}
            {/each}
            {#if restCount > 0}
              {#if !hiddenColsExpanded}
                <button
                  onclick={() => { hiddenColsExpanded = true; }}
                  class="flex items-center gap-0.5 px-1.5 py-0.5 text-xs rounded border border-zinc-700 bg-zinc-800/40 text-zinc-500 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                  title="Visa alla {allHiddenCols.length} gömda kolumner"
                >
                  +{restCount}
                  <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>
                </button>
              {:else}
                {#each allHiddenCols.slice(3) as item (item.col)}
                  {#if item.manual}
                    <button
                      onclick={() => { hiddenCols = new Set([...hiddenCols].filter(c => c !== item.col)); }}
                      class="px-1.5 py-0.5 text-xs rounded border border-zinc-700 bg-zinc-800/60 text-zinc-400 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                      title="Visa kolumn"
                    >{item.col}</button>
                  {:else}
                    <button
                      onclick={() => { modeShownOverride = new Set([...modeShownOverride, item.col]); }}
                      class="px-1.5 py-0.5 text-xs rounded border border-dashed border-zinc-700 bg-zinc-800/60 text-zinc-500 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                      title="Visa kolumn (gömd av kolumnläget {COLUMN_MODE_LABELS[columnMode]})"
                    >{item.col}</button>
                  {/if}
                {/each}
                <button
                  onclick={() => { hiddenColsExpanded = false; }}
                  class="flex items-center gap-0.5 px-1.5 py-0.5 text-xs rounded border border-zinc-700 bg-zinc-800/40 text-zinc-500 hover:text-white hover:border-zinc-500 cursor-pointer transition-colors"
                  title="Visa färre"
                >
                  <svg xmlns="http://www.w3.org/2000/svg" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5" stroke-linecap="round" stroke-linejoin="round"><path d="m15 18-6-6 6-6"/></svg>
                </button>
              {/if}
            {/if}
          </div>
        {/if}

        <!-- Tabell (scrollar, sticky header fungerar här) -->
        <div class="flex-1 overflow-auto min-h-0" use:hscroll>
          <table class="min-w-full text-left border-collapse" style="font-size: var(--table-font-size, 12px)">
            <thead>
              <tr>
                <th class="sticky top-0 w-8 px-2 bg-zinc-950 border-b border-zinc-800 z-10 select-none">
                  <span class="invisible block">x</span>
                  <div class="mt-1 border border-transparent rounded flex items-stretch aspect-square" style="height: 1.375rem; margin-left: -1px">
                  <div
                    class="flex-1 rounded-sm border-2 flex items-center justify-center cursor-pointer transition-colors
                      {allSelected ? 'bg-amber-400 border-amber-400' : pageAllSelected ? 'bg-white border-white' : pageAnySelected ? 'border-zinc-400' : 'border-zinc-600 hover:border-zinc-400'}"
                    title={allSelected ? 'Avmarkera alla' : pageAllSelected ? 'Markera alla (' + filteredRows.length + ')' : 'Markera sidan'}
                    onclick={() => {
                      if (allSelected) {
                        selectedRows = new Set();
                      } else if (pageAllSelected) {
                        selectedRows = new Set(filteredRows.map(r => r.i));
                      } else {
                        const s = new Set(selectedRows);
                        pagedRows.forEach(r => s.add(r.i));
                        selectedRows = s;
                      }
                    }}
                  >
                    {#if allSelected}
                      <svg width="8" height="8" viewBox="0 0 8 8" fill="none">
                        <path d="M1.5 4L3.5 6L6.5 2" stroke="#18181b" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
                      </svg>
                    {:else if pageAllSelected}
                      <svg width="8" height="8" viewBox="0 0 8 8" fill="none">
                        <path d="M1.5 4L3.5 6L6.5 2" stroke="#18181b" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
                      </svg>
                    {:else if pageAnySelected}
                      <svg width="8" height="2" viewBox="0 0 8 2" fill="none">
                        <line x1="1" y1="1" x2="7" y2="1" stroke="#a1a1aa" stroke-width="1.5" stroke-linecap="round"/>
                      </svg>
                    {/if}
                  </div>
                  </div>
                </th>
                <th class="sticky top-0 px-1 bg-zinc-950 border-b border-zinc-800 z-10 select-none">
                  <span class="invisible block text-xs">x</span>
                  <span class="mt-1 flex gap-0.5 text-xs items-center" style="height: 1.375rem">
                    {#each ROW_INDICATORS as ind}
                      {#if visibleIndicators.has(ind.key)}
                        <span
                          class="cursor-pointer opacity-30 hover:opacity-60 transition-opacity"
                          title="Dölj {ind.label}"
                          onclick={() => { const s = new Set(visibleIndicators); s.delete(ind.key); visibleIndicators = s; }}
                        >{ind.icon}</span>
                      {:else}
                        <span
                          class="cursor-pointer opacity-20 hover:opacity-50 transition-opacity text-zinc-400 leading-none"
                          style="font-size:6px"
                          title="Visa {ind.label}"
                          onclick={() => { const s = new Set(visibleIndicators); s.add(ind.key); visibleIndicators = s; }}
                        >●</span>
                      {/if}
                    {/each}
                  </span>
                </th>
                {#each result.columns as col}
                  {#if !hiddenCols.has(col) && !modeHiddenCols.has(col)}
                  {@const colDesc = aiExpl["bolag"]?.[col] ?? aiExpl["arsredovisningar"]?.[col] ?? aiExpl["kontakter"]?.[col] ?? aiExpl["webbplatser"]?.[col]}
                  <th
                    title={colDesc}
                    class="group sticky top-0 px-3 py-2 font-medium whitespace-nowrap border-b border-zinc-800 z-10 select-none transition-colors
                      {sortKeys.some(k => k.col === col)
                        ? 'bg-zinc-800 text-white'
                        : 'bg-zinc-950 text-zinc-400 hover:text-zinc-200 hover:bg-zinc-900'}"
                  >
                    <span class="flex items-center gap-1">
                      <span class="cursor-pointer" title="Sortera" onclick={() => handleHeaderClick(col)}>
                        {columnLabel(col)}
                        {#if sortKeys.findIndex(k => k.col === col) !== -1}
                          {@const k = sortKeys.find(k => k.col === col)!}
                          {@const pos = sortKeys.findIndex(k => k.col === col) + 1}
                          <span class="ml-1 text-amber-400">
                            {k.dir === "ASC" ? "↑" : "↓"}{sortKeys.length > 1 ? pos : ""}
                          </span>
                        {/if}
                      </span>
                      <button
                        onclick={() => { hiddenCols = new Set([...hiddenCols, col]); }}
                        class="opacity-0 group-hover:opacity-60 hover:!opacity-100 text-green-500 transition-opacity cursor-pointer leading-none"
                        title="Göm kolumn"
                      >×</button>
                    </span>
                    <input
                      type="text"
                      placeholder="filtrera…"
                      value={colFilters[col] ?? ""}
                      oninput={(e) => { colFilters = { ...colFilters, [col]: (e.target as HTMLInputElement).value }; currentPage = 0; }}
                      onclick={(e) => e.stopPropagation()}
                      class="mt-1 w-full min-w-0 px-1.5 py-0.5 text-xs font-normal rounded border
                        {colFilters[col] ? 'border-amber-600 bg-amber-950/40 text-white' : 'border-zinc-700 bg-zinc-900 text-zinc-400'}
                        placeholder-zinc-600 focus:outline-none focus:border-zinc-500 transition-colors"
                    />
                  </th>
                  {/if}
                {/each}
              </tr>
            </thead>
            <tbody onmouseenter={() => { if (collapseSearch) { searchVisible = false; showSnippets = false; } }}>
              {#each pagedRows as { row, i }}
                {@const crmMeta = getRowMeta(i)}
                {@const crm = crmMeta ? crmByOrgnr.get(crmMeta.orgnr) : undefined}
                <tr
                  class="border-b border-zinc-900 select-none transition-colors cursor-pointer
                    {selectedRows.has(i) ? 'bg-zinc-700/40 hover:bg-zinc-700/50' : i % 2 === 0 ? 'hover:bg-zinc-800/40' : 'bg-zinc-900/30 hover:bg-zinc-800/40'}
                    {crm ? 'border-l-2 ' + (CRM_BORDER[crm.status] ?? '') : ''}"
                  onclick={(e) => onRowClick(e, i)}
                  oncontextmenu={(e) => openContextMenu(e, i)}
                  onmouseenter={() => {
                    hoveredRow = i;
                    if (dragging) {
                      const s = new Set(selectedRows);
                      if (dragAdding) s.add(i); else s.delete(i);
                      selectedRows = s;
                    }
                  }}
                  onmouseleave={() => hoveredRow = null}
                >
                  <td
                    class="px-2 w-8 cursor-pointer"
                    onmousedown={(e) => onCheckboxDown(e, i)}
                    onclick={(e) => e.stopPropagation()}
                  >
                    <div
                      class="w-3.5 h-3.5 rounded-sm border-2 flex items-center justify-center transition-colors
                        {selectedRows.has(i) ? 'bg-white border-white' : crm ? (CRM_BOX[crm.status] ?? '') : 'border-zinc-600 hover:border-zinc-400'}"
                      title={!selectedRows.has(i) && crm ? `${CRM_LABELS[crm.status] ?? crm.status}${crm.notis ? ' — ' + crm.notis : ''}` : undefined}
                    >
                      {#if selectedRows.has(i)}
                        <svg width="8" height="8" viewBox="0 0 8 8" fill="none">
                          <path d="M1.5 4L3.5 6L6.5 2" stroke="#18181b" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
                        </svg>
                      {:else if crm?.notis}
                        <span class="text-[8px] leading-none font-bold text-zinc-900">N</span>
                      {/if}
                    </div>
                  </td>
                  <td class="px-1 whitespace-nowrap" onclick={(e) => e.stopPropagation()}>
                    <span class="flex gap-0.5 text-xs items-center">
                      {#each ROW_INDICATORS as ind}
                        {#if visibleIndicators.has(ind.key)}
                          {@const idx = result.columns.indexOf(ind.key)}
                          {@const active = idx !== -1 && row[idx] !== null && row[idx] !== undefined && row[idx] !== ""}
                          <span
                            class="transition-opacity {active ? 'opacity-70 hover:opacity-100 cursor-pointer' : 'opacity-10'}"
                            title={active ? INDICATOR_TITLES[ind.key] : ''}
                            onclick={(e) => { if (active) { e.stopPropagation(); onIndicatorClick(ind.key, i); } }}
                          >{ind.icon}</span>
                        {/if}
                      {/each}
                    </span>
                  </td>
                  {#each result.columns as col, colIdx}
                    {#if !hiddenCols.has(col) && !modeHiddenCols.has(col)}
                    {@const isOrgnrCol = col === "orgnr"}
                    {@const orgformIdx = isOrgnrCol ? result.columns.indexOf("orgform") : -1}
                    {@const isMaskedEnskild = isOrgnrCol && orgformIdx !== -1 && row[orgformIdx] === "E-ORGFO"}
                    <td class="px-3 py-1.5 whitespace-nowrap max-w-xs truncate text-zinc-300"
                      oncontextmenu={(e) => { e.stopPropagation(); openContextMenu(e, i, row[colIdx] !== null && row[colIdx] !== undefined ? String(row[colIdx]) : undefined); }}
                      ondblclick={(e) => { e.stopPropagation(); if (row[colIdx] !== null && row[colIdx] !== undefined) { const v = String(row[colIdx]); navigator.clipboard.writeText(v); flashCopied(v); } }}
                    >
                      {#if row[colIdx] === null}
                        <span class="text-zinc-600">NULL</span>
                      {:else if isMaskedEnskild}
                        <span class="text-zinc-500" title="Enskild firma — organisationsnumret visas inte av integritetsskäl (motsvarar ägarens personnummer)">**********</span>
                      {:else if CODE_VALUE_LABELS[col]?.[String(row[colIdx])]}
                        <span title={CODE_VALUE_LABELS[col][String(row[colIdx])]}>{String(row[colIdx])}</span>
                      {:else}
                        {String(row[colIdx])}
                      {/if}
                    </td>
                    {/if}
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>

        <!-- Sidfot (fast, scrollar inte) -->
        <div class="shrink-0 flex items-center justify-between px-4 py-2 border-t border-zinc-800 text-xs text-zinc-500">
          <span>
            {currentPage * pageSize + 1}–{Math.min((currentPage + 1) * pageSize, filteredRows.length)}
            av {filteredRows.length} rader
            {#if hasColFilters}
              <button
                onclick={() => { colFilters = {}; currentPage = 0; }}
                class="ml-2 px-1.5 py-0.5 rounded bg-amber-800/50 text-amber-300 hover:bg-amber-700/50 cursor-pointer transition-colors"
              >rensa filter ×</button>
            {/if}
            {#if excludedRows.size > 0}
              <span class="text-zinc-600">({excludedRows.size} dolda)</span>
            {/if}
            {#if selectedRows.size > 0}
              <span class="text-amber-400">· {selectedRows.size} markerade</span>
            {/if}
            {#if copiedFeedback}
              <span class="text-green-400">· {copiedFeedback}</span>
            {/if}
          </span>
          <div class="flex items-center gap-3">
            <label class="flex items-center gap-1.5">
              Rader per sida
              <select
                bind:value={pageSize}
                onchange={() => currentPage = 0}
                class="appearance-none bg-zinc-800 border border-zinc-700 rounded px-1.5 py-0.5 text-white cursor-pointer"
              >
                {#each pageSizes as s}
                  <option value={s}>{s}</option>
                {/each}
              </select>
            </label>
            <div class="flex items-center gap-1">
              <button
                class="px-2 py-1 rounded bg-zinc-800 hover:bg-zinc-700 disabled:opacity-30 cursor-pointer disabled:cursor-default transition-colors text-base font-bold text-zinc-300"
                disabled={currentPage === 0}
                onclick={() => currentPage--}
              >←</button>
              <span>{currentPage + 1} / {totalPages}</span>
              <button
                class="px-2 py-1 rounded bg-zinc-800 hover:bg-zinc-700 disabled:opacity-30 cursor-pointer disabled:cursor-default transition-colors text-base font-bold text-zinc-300"
                disabled={currentPage >= totalPages - 1}
                onclick={() => currentPage++}
              >→</button>
            </div>
          </div>
        </div>
      {/if}
    </div>
  {/if}
</div>

{#if !searchVisible && (aiQuery.trim() || selectedLan.size > 0 || selectedSni.size > 0)}
  <div class="fixed z-30 left-1/2 flex items-center gap-2" style="top:20px; transform:translate(-50%,-50%)">
    {#if aiQuery.trim()}
      <button
        class="flex items-center gap-2 px-3 py-1 rounded-full border border-zinc-700 bg-zinc-900/90 backdrop-blur text-xs text-zinc-300 hover:border-zinc-500 hover:text-white transition-colors cursor-pointer select-none"
        onclick={() => searchVisible = true}
        title="Klicka för att visa sökfältet"
      >
        <svg width="10" height="10" viewBox="0 0 16 16" fill="none" class="text-zinc-500 shrink-0">
          <circle cx="6.5" cy="6.5" r="4.5" stroke="currentColor" stroke-width="1.5"/>
          <path d="M10 10l3 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/>
        </svg>
        <span class="max-w-xs truncate">{aiQuery.trim().slice(0, 60)}{aiQuery.trim().length > 60 ? '…' : ''}</span>
      </button>
    {/if}
    {#if selectedLan.size > 0}
      <button
        class="flex items-center gap-1.5 px-2.5 py-1 rounded-full border border-amber-700 bg-amber-950/80 backdrop-blur text-xs text-amber-300 hover:border-amber-500 hover:text-amber-100 transition-colors cursor-pointer select-none"
        onclick={() => searchVisible = true}
        title="Klicka för att visa sökfältet — länfilter aktivt"
      >Län: {selectedLan.size}</button>
    {/if}
    {#if selectedSni.size > 0}
      <button
        class="flex items-center gap-1.5 px-2.5 py-1 rounded-full border border-amber-700 bg-amber-950/80 backdrop-blur text-xs text-amber-300 hover:border-amber-500 hover:text-amber-100 transition-colors cursor-pointer select-none"
        onclick={() => searchVisible = true}
        title="Klicka för att visa sökfältet — SNI-filter aktivt"
      >SNI: {selectedSni.size}</button>
    {/if}
  </div>
{/if}

{#if showHistory && sqlDropdownPos}
  <div class="fixed inset-0 z-40" onclick={() => showHistory = false}></div>
  <div
    class="fixed z-50 max-h-64 overflow-y-auto rounded-lg border border-zinc-700 bg-zinc-900 shadow-xl"
    style="left:{sqlDropdownPos.x}px; top:{sqlDropdownPos.y}px; width:{sqlDropdownPos.width}px;"
    use:rowscroll={28}
  >
    <HistoryPanel
      items={queryHistory}
      onselect={(sql) => { sqlQuery = sql; lastAiBaseSql = ""; showHistory = false; runQuery(true); }}
      onremove={removeFromHistory}
    />
  </div>
{/if}
{#if showSchema && sqlDropdownPos}
  <div class="fixed inset-0 z-40" onclick={() => showSchema = false}></div>
  <div
    class="fixed z-50 w-[640px] overflow-y-auto rounded-lg border border-zinc-700 bg-zinc-900 shadow-xl"
    style="right:{sqlDropdownPos.right}px; top:{sqlDropdownPos.y}px; max-height:{sqlDropdownPos.maxHeight}px;"
  >
    <SchemaPanel {dbPath} />
  </div>
{/if}

{#if lanDropdownOpen && lanDropdownPos}
  <div class="fixed inset-0 z-40" onclick={() => closeLanDropdown()}></div>
  <div
    class="fixed z-50 w-44 max-h-[70vh] overflow-y-auto rounded-md border border-zinc-700 bg-zinc-900 shadow-xl py-1"
    style="left:{lanDropdownPos.x}px; top:{lanDropdownPos.y}px;"
  >
    {#if selectedLan.size > 0}
      <div class="flex items-center justify-between px-2.5 py-1 border-b border-zinc-800 mb-1">
        <span class="text-[10px] text-zinc-500">{selectedLan.size} valda</span>
        <button type="button" onclick={() => selectedLan = new Set()} class="text-[10px] text-zinc-500 hover:text-zinc-300 transition-colors cursor-pointer">rensa</button>
      </div>
    {/if}
    {#each LAN_LIST as { code, name }}
      <button
        type="button"
        onclick={() => toggleLan(code)}
        class="w-full text-left px-2.5 py-1.5 text-xs transition-colors cursor-pointer
          {selectedLan.has(code) ? 'bg-amber-950/40 text-amber-300' : 'text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200'}"
      >{name}</button>
    {/each}
  </div>
{/if}

{#if sniDropdownOpen && sniDropdownPos}
  <div class="fixed inset-0 z-40" onclick={() => closeSniDropdown()}></div>
  <div
    class="fixed z-50 w-80 max-h-[70vh] overflow-y-auto rounded-md border border-zinc-700 bg-zinc-900 shadow-xl py-1 flex flex-col"
    style="right:{sniDropdownPos.x}px; top:{sniDropdownPos.y}px;"
  >
    <div class="px-2 pb-1.5 sticky top-0 bg-zinc-900 border-b border-zinc-800 mb-1">
      <input
        bind:value={sniSearchQuery}
        autofocus
        placeholder="Sök kod eller bransch (t.ex. 62 eller frisör)..."
        class="w-full bg-zinc-800 border border-zinc-700 rounded px-2 py-1.5 text-xs text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-500"
      />
      {#if selectedSni.size > 0}
        <div class="flex items-center justify-between pt-1.5">
          <span class="text-[10px] text-zinc-500">{selectedSni.size} valda</span>
          <button type="button" onclick={() => selectedSni = new Set()} class="text-[10px] text-zinc-500 hover:text-zinc-300 transition-colors cursor-pointer">rensa</button>
        </div>
      {/if}
    </div>
    {#if sniCodes.length === 0}
      <div class="px-2.5 py-2 text-xs text-zinc-500">
        Ingen SNI-kodlista hittades i databasen — ladda ner en ny databas (Fönster &gt; Ladda ner databas) för att få tillgång till SNI-filtret.
      </div>
    {:else if sniFiltered.length === 0}
      <div class="px-2.5 py-2 text-xs text-zinc-500">Inga koder matchar "{sniSearchQuery}"</div>
    {:else}
      {#each sniFiltered as { kod, namn }}
        <button
          type="button"
          onclick={() => toggleSni(kod)}
          title="{kod} — {namn}"
          class="w-full text-left px-2.5 py-1.5 text-xs transition-colors cursor-pointer flex items-baseline gap-1.5
            {selectedSni.has(kod) ? 'bg-amber-950/40 text-amber-300' : 'text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200'}"
        >
          <span class="shrink-0 font-mono text-[10px] text-zinc-500">{kod}</span>
          <span class="truncate">{namn}</span>
        </button>
      {/each}
      {#if sniCodes.length > sniFiltered.length && sniFiltered.length >= 200}
        <div class="px-2.5 py-1 text-[10px] text-zinc-600">Visar 200 av {sniCodes.length} — skriv för att söka vidare</div>
      {/if}
    {/if}
  </div>
{/if}

{#if quickSaveOpen && quickSavePopoverPos}
  <div class="fixed inset-0 z-40" onclick={() => quickSaveOpen = false}></div>

  <div
    class="fixed z-50 w-64 bg-zinc-900 border border-zinc-700 rounded-lg shadow-2xl p-3"
    style="left:{quickSavePopoverPos.x}px; top:{quickSavePopoverPos.y}px;"
  >
    {#if quickSaveDone}
      <p class="text-sm text-green-400 text-center py-2">Sparat!</p>
    {:else}
      <h3 class="text-xs font-medium text-zinc-400 mb-2">Spara sökning</h3>
      <input
        bind:value={quickSaveName}
        placeholder="Namn..."
        autofocus
        class="w-full bg-zinc-800 border border-zinc-700 rounded px-2 py-1.5 text-sm text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-500 mb-2"
        onkeydown={(e) => { if (e.key === 'Enter') doQuickSave(); if (e.key === 'Escape') quickSaveOpen = false; }}
      />
      {#if quickSaveTabs.length > 5}
        <input
          bind:value={quickSaveGroupFilter}
          placeholder="Filtrera grupper..."
          class="w-full bg-zinc-800 border border-zinc-700 rounded px-2 py-1.5 text-sm text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-500 mb-1.5"
        />
      {/if}
      <div class="max-h-32 overflow-y-auto mb-2 flex flex-col gap-0.5">
        {#each quickSaveTabs.filter(t => !quickSaveGroupFilter || t.name.toLowerCase().includes(quickSaveGroupFilter.toLowerCase())) as tab}
          <button
            onclick={() => { quickSaveGroupId = tab.id; quickSaveCreatingNew = false; }}
            class="text-left px-2 py-1 rounded text-xs transition-colors cursor-pointer
              {quickSaveGroupId === tab.id && !quickSaveCreatingNew ? 'bg-zinc-700 text-white' : 'text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200'}"
          >{tab.name}</button>
        {/each}
        <button
          onclick={() => { quickSaveCreatingNew = true; quickSaveGroupId = null; }}
          class="text-left px-2 py-1 rounded text-xs transition-colors cursor-pointer
            {quickSaveCreatingNew ? 'bg-zinc-700 text-white' : 'text-zinc-400 hover:bg-zinc-800 hover:text-zinc-200'}"
        >+ Ny grupp</button>
      </div>
      {#if quickSaveCreatingNew}
        <input
          bind:value={quickSaveNewGroupName}
          placeholder="Gruppnamn (tomt = samma som snippet)..."
          class="w-full bg-zinc-800 border border-zinc-700 rounded px-2 py-1.5 text-sm text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-500 mb-2"
          onkeydown={(e) => { if (e.key === 'Enter') doQuickSave(); if (e.key === 'Escape') quickSaveOpen = false; }}
        />
      {/if}
      <div class="flex justify-end gap-2">
        <button onclick={() => quickSaveOpen = false} class="px-2 py-1 text-xs text-zinc-500 hover:text-zinc-300 cursor-pointer transition-colors">Avbryt</button>
        <button
          onclick={doQuickSave}
          disabled={quickSaveBusy || !quickSaveName.trim() || (!quickSaveGroupId && !quickSaveCreatingNew)}
          class="px-3 py-1 text-xs bg-white text-zinc-900 font-medium rounded hover:bg-zinc-200 cursor-pointer disabled:opacity-50 transition-colors"
        >{quickSaveBusy ? "..." : "Spara"}</button>
      </div>
    {/if}
  </div>
{/if}

{#if kartaPanel}
  <KartaPanel bolag={kartaPanel} onclose={() => kartaPanel = null} />
{/if}

{#if kartaSearch}
  <KartaPanel
    bolag={[]}
    searchMode={true}
    {dbPath}
    onsearchresult={onKartaSearchResult}
    onclose={() => kartaSearch = false}
  />
{/if}

{#if nyckeltaPanel}
  <NyckeltaPanel
    {dbPath}
    orgnr={nyckeltaPanel.orgnr}
    orgnamn={nyckeltaPanel.orgnamn}
    onclose={() => nyckeltaPanel = null}
  />
{/if}

{#if kontakterPanel}
  <KontakterPanel
    {dbPath}
    orgnr={kontakterPanel.orgnr}
    orgnamn={kontakterPanel.orgnamn}
    onclose={() => kontakterPanel = null}
  />
{/if}

{#if contextMenu}
  {@const rowIdx = contextMenu.rowIdx}
  <ContextMenu
    x={contextMenu.x}
    y={contextMenu.y}
    onclose={() => contextMenu = null}
    items={[
      contextMenu.cellValue !== undefined
        ? { label: `Kopiera "${contextMenu.cellValue.length > 30 ? contextMenu.cellValue.slice(0, 30) + "…" : contextMenu.cellValue}" (dubbelklicka på cell)`, action: () => navigator.clipboard.writeText(contextMenu!.cellValue ?? "") }
        : { label: "Dubbelklicka på en cell för att kopiera värdet", action: () => {}, disabled: true },
      contextMenu.url
        ? { label: `Öppna webbplats: ${contextMenu.url.length > 40 ? contextMenu.url.slice(0, 40) + "…" : contextMenu.url}`, action: () => openUrl(contextMenu!.url!) }
        : { label: "Ingen webbadress för denna rad", action: () => {}, disabled: true },
      (() => {
        const meta = getRowMeta(rowIdx);
        if (!meta) return { label: "Ingen orgnr på denna rad", action: () => {}, disabled: true };
        const nettoIdx = result?.columns.indexOf("nettoomsattning") ?? -1;
        const hasArData = nettoIdx !== -1 && result?.rows[rowIdx]?.[nettoIdx] !== null && result?.rows[rowIdx]?.[nettoIdx] !== undefined && result?.rows[rowIdx]?.[nettoIdx] !== "";
        const name = meta.orgnamn.length > 35 ? meta.orgnamn.slice(0, 35) + "…" : meta.orgnamn;
        return hasArData
          ? { label: `Visa nyckeltal: ${name}`, action: () => { nyckeltaPanel = meta; } }
          : { label: `Visa nyckeltal: ${name}`, action: () => {}, disabled: true };
      })(),
      (() => {
        const rows = getKartaRows(selectedRows.size > 0 ? [...selectedRows] : [rowIdx]);
        const label = selectedRows.size > 1 ? `Visa ${selectedRows.size} markerade på karta` : "Visa på karta";
        return rows.length > 0
          ? { label, action: () => { kartaPanel = rows; } }
          : { label: "Ingen kartdata på dessa rader", action: () => {}, disabled: true };
      })(),
      { separator: true },
      ...(() => {
        const meta = getRowMeta(rowIdx);
        if (!meta) return [{ label: "Ingen orgnr på denna rad", action: () => {}, disabled: true }];
        const current = crmByOrgnr.get(meta.orgnr);
        const kon = selectedRows.size > 1
          ? [...selectedRows].map(i => getRowMeta(i)).filter((m): m is { orgnr: string; orgnamn: string } => !!m)
          : [];
        const items: MenuItem[] = [
          { label: current?.status === "het" ? "✓ CRM: Het" : "CRM: Het", action: () => setCrmStatus(meta.orgnr, meta.orgnamn, "het") },
          { label: current?.status === "kall" ? "✓ CRM: Kall" : "CRM: Kall", action: () => setCrmStatus(meta.orgnr, meta.orgnamn, "kall") },
          { label: current?.status === "aterkom" ? "✓ CRM: Återkomst senare" : "CRM: Återkomst senare", action: () => setCrmStatus(meta.orgnr, meta.orgnamn, "aterkom") },
          kon.length > 1
            ? { label: `CRM: Hantera (${kon.length})`, action: () => { openCrmManager(kon); } }
            : { label: "CRM: Hantera...", action: () => { openCrmManager([meta]); } },
        ];
        return items;
      })(),
      { separator: true },
      {
        label: `Exportera markerade (${selectedRows.size})`,
        action: () => exportPanel = { rows: filteredRows.filter(({ i }) => selectedRows.has(i)).map(({ row }) => row), label: "markerade rader" },
        disabled: selectedRows.size === 0,
      },
      {
        label: `Exportera alla i listan (${filteredRows.length})`,
        action: () => exportPanel = { rows: filteredRows.map(({ row }) => row), label: "alla rader" },
        disabled: filteredRows.length === 0,
      },
      { separator: true },
      {
        label: `Kopiera markerade som CSV (med header)`,
        action: () => copySelectedAsCSV(true),
        disabled: selectedRows.size === 0,
      },
      {
        label: `Kopiera markerade som CSV (utan header)`,
        action: () => copySelectedAsCSV(false),
        disabled: selectedRows.size === 0,
      },
      {
        label: "Avmarkera alla",
        action: () => { selectedRows = new Set(); },
        disabled: selectedRows.size === 0,
      },
      { separator: true },
      {
        label: "Ta bort denna rad",
        action: () => deleteRow(rowIdx),
      },
      { separator: true },
      {
        label: `Ta bort markerade (${selectedRows.size})`,
        action: deleteSelected,
        disabled: selectedRows.size === 0,
      },
      {
        label: `Ta bort omarkerade`,
        action: deleteUnselected,
        disabled: selectedRows.size === 0,
      },
      { separator: true },
      {
        label: `Återställ alla (${excludedRows.size} dolda)`,
        action: restoreAll,
        disabled: excludedRows.size === 0,
      },
    ]}
  />
{/if}

{#if exportPanel && result}
  <ExportPanel
    rows={exportPanel.rows}
    columns={result.columns}
    label={exportPanel.label}
    onclose={() => exportPanel = null}
  />
{/if}

{#if crmManagerInitial}
  <CrmManager
    {dbPath}
    initial={crmManagerInitial}
    onclose={() => { crmManagerInitial = null; }}
    onchanged={loadCrm}
  />
{/if}

{#if sackDialog}
  <div
    class="fixed inset-0 z-50 flex items-center justify-center bg-black/50"
    role="dialog"
    aria-modal="true"
    onclick={() => { sackDialog = null; }}
  >
    <div
      class="bg-zinc-900 border border-zinc-700 rounded-xl p-5 w-80 shadow-2xl"
      onclick={(e) => e.stopPropagation()}
    >
      {#if sackResult}
        <p class="text-sm text-zinc-200 mb-3">
          {sackResult.tillagda} bolag {sackDialog === "ny" ? "skapade i ny säck" : "tillagda"}.
        </p>
        {#if sackResult.ignorerade > 0 || sackResult.duplikater > 0}
          <div class="flex flex-col gap-1 mb-3">
            {#if sackResult.ignorerade > 0}
              <p class="text-xs text-zinc-400">{sackResult.ignorerade} ignorerades — e-post saknas.</p>
              <p class="text-xs text-zinc-600">Tips: sök med "med email" i AI-söket.</p>
            {/if}
            {#if sackResult.duplikater > 0}
              <p class="text-xs text-zinc-400 {sackResult.ignorerade > 0 ? 'mt-1' : ''}">{sackResult.duplikater} hoppades över — finns redan i säcken.</p>
            {/if}
          </div>
        {/if}
        <div class="flex justify-end gap-2">
          <button onclick={() => { sackDialog = null; sackResult = null; }} class="px-3 py-1.5 text-xs text-zinc-400 hover:text-white cursor-pointer transition-colors">Stäng</button>
          {#if onOpenMail}
            <button onclick={() => { sackDialog = null; sackResult = null; onOpenMail!(); }} class="px-3 py-1.5 text-xs bg-white text-zinc-900 font-medium rounded hover:bg-zinc-200 cursor-pointer transition-colors">Gå till utskick</button>
          {/if}
        </div>
      {:else if sackDialog === "ny"}
        <h2 class="text-sm font-medium text-zinc-200 mb-1">Skapa brevsäck</h2>
        <p class="text-xs text-zinc-500 mb-3">{selectedRows.size} markerade — bolag utan e-post ignoreras.</p>
        <input
          bind:value={sackNamn}
          placeholder="Namn på säcken..."
          autofocus
          onkeydown={(e) => e.key === "Enter" && skapaSackFranMarkerade()}
          class="w-full bg-zinc-800 border border-zinc-700 rounded px-3 py-2 text-sm text-zinc-200 placeholder-zinc-600 focus:outline-none focus:border-zinc-500 mb-3"
        />
        {#if sackError}<p class="text-xs text-red-400 mb-2">{sackError}</p>{/if}
        <div class="flex justify-end gap-2">
          <button onclick={() => sackDialog = null} class="px-3 py-1.5 text-xs text-zinc-400 hover:text-white cursor-pointer transition-colors">Avbryt</button>
          <button
            onclick={skapaSackFranMarkerade}
            disabled={sackBusy || !sackNamn.trim()}
            class="px-3 py-1.5 text-xs bg-white text-zinc-900 font-medium rounded hover:bg-zinc-200 cursor-pointer disabled:opacity-50 transition-colors"
          >{sackBusy ? "..." : "Skapa"}</button>
        </div>
      {:else}
        <h2 class="text-sm font-medium text-zinc-200 mb-1">Lägg till i brevsäck</h2>
        <p class="text-xs text-zinc-500 mb-3">{selectedRows.size} markerade — bolag utan e-post ignoreras.</p>
        {#if sackarList.length === 0}
          <p class="text-xs text-zinc-500 mb-3">Inga säckar finns. Skapa en under Utskick → Säckar.</p>
        {:else}
          <div class="flex flex-col gap-1 max-h-52 overflow-y-auto mb-3">
            {#each sackarList as s}
              <button
                onclick={() => laggTillISack(s.id)}
                disabled={sackBusy}
                class="text-left px-3 py-2 rounded text-sm text-zinc-300 hover:bg-zinc-800 hover:text-white transition-colors cursor-pointer disabled:opacity-50"
              >{s.namn} <span class="text-zinc-600 text-xs">({s.antal} bolag)</span></button>
            {/each}
          </div>
        {/if}
        {#if sackError}<p class="text-xs text-red-400 mb-2">{sackError}</p>{/if}
        <button onclick={() => sackDialog = null} class="px-3 py-1.5 text-xs text-zinc-400 hover:text-white cursor-pointer transition-colors">Stäng</button>
      {/if}
    </div>
  </div>
{/if}

<style>
  .no-scrollbar::-webkit-scrollbar { display: none; }
  .no-scrollbar { scrollbar-width: none; }

  @keyframes ai-spin {
    to { transform: rotate(360deg); }
  }
  @keyframes ai-pulse-shadow {
    0%, 100% { box-shadow: 0 0 8px 1px rgba(255, 51, 102, 0.35), 0 0 20px 2px rgba(0, 255, 136, 0.15); }
    50%       { box-shadow: 0 0 14px 2px rgba(255, 204, 0, 0.45), 0 0 30px 4px rgba(255, 51, 102, 0.2); }
  }

  .ai-tab {
    background: rgb(63 63 70); /* zinc-700 */
  }
  .column-mode-tab {
    background: rgb(24 24 27); /* zinc-900 */
  }
  .column-mode-tab:hover {
    background: rgb(39 39 42); /* zinc-800 */
  }
  .ai-tab.ai-focused:not(.ai-thinking) {
    background: rgb(113 113 122); /* zinc-500 */
  }
  .ai-tab.ai-thinking {
    background: transparent;
    overflow: hidden;
    animation: ai-pulse-shadow 2s ease-in-out infinite;
  }
  .ai-tab.ai-thinking::before {
    content: '';
    position: absolute;
    width: 200%;
    height: 400%;
    top: -150%;
    left: -50%;
    background: conic-gradient(
      from 0deg,
      transparent 10%,
      #ff3366 25%,
      #ffcc00 50%,
      #00ff88 75%,
      transparent 90%
    );
    animation: ai-spin 1.4s linear infinite;
    z-index: 0;
  }

  .ai-glow-wrapper {
    position: relative;
    border-radius: 0.375rem;
    padding: 2px;
    background: rgb(63 63 70); /* zinc-700 */
    overflow: hidden;
  }
  .ai-glow-wrapper:focus-within:not(.ai-thinking) {
    background: rgb(113 113 122); /* zinc-500 */
  }
  .ai-glow-wrapper.ai-thinking {
    background: transparent;
    animation: ai-pulse-shadow 2s ease-in-out infinite;
    /* Kompaktknappen sitter direkt till vänster med z-10 — utan detta
       skär dess ogenomskinliga kant av den pulserande box-shadow-glowen
       (som annars bleder ut ~20-30px och inte klipps av overflow:hidden).
       Höj bara stackningsordningen medan AI:n tänker, så glowen målas
       över knappen istället för att klippas bakom den. */
    z-index: 20;
  }
  .ai-glow-wrapper.ai-thinking::before {
    content: '';
    position: absolute;
    width: 200%;
    height: 200%;
    top: -50%;
    left: -50%;
    background: conic-gradient(
      from 0deg,
      transparent 10%,
      #ff3366 25%,
      #ffcc00 50%,
      #00ff88 75%,
      transparent 90%
    );
    animation: ai-spin 1.4s linear infinite;
    z-index: 0;
  }
  .ai-glow-input {
    position: relative;
    z-index: 1;
    display: block;
    background: rgb(24 24 27); /* zinc-900 */
    border-radius: 4px;
    border: none;
    transition: height 0.3s ease;
  }
  @keyframes save-fade-in {
    from { opacity: 0; }
    to   { opacity: 1; }
  }
  .save-fade-in {
    animation: save-fade-in 0.15s ease both;
  }
  @keyframes save-blink-border {
    0%, 100% { border-color: rgb(34 197 94); }   /* green-500 */
    50%       { border-color: rgba(34, 197, 94, 0.25); }
  }
  .save-blink-border {
    border-color: rgb(34 197 94);
    animation: save-blink-border 0.5s ease 2;
  }
</style>

