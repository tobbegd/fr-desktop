import { LAN_LIST } from "./lan";

const COLUMN_DESCRIPTIONS_FALLBACK: Record<string, string> = {
  orgnamn:        "företagets namn — använd ulow(orgnamn) LIKE för sökning",
  orgnr:          "organisationsnummer",
  orgform:        "bolagsform/juridisk form — lagras som Bolagsverkets kod med suffix -ORGFO: AB-ORGFO (aktiebolag), E-ORGFO (enskild firma/enskild näringsidkare), HB-ORGFO (handelsbolag), KB-ORGFO (kommanditbolag), BRF-ORGFO (bostadsrättsförening), EK-ORGFO (ekonomisk förening). Matcha ALLTID med fullständig kod inkl. -ORGFO-suffix, ALDRIG bara 'E' eller 'AB' — INTE bransch eller verksamhet",
  aktiv:          "1 om aktivt bolag, 0 om inaktivt",
  postort:        "ort/stad — sök med ulow(postort) LIKE '%stockholm%'",
  postnummer:     "postnummer",
  gatuadress:     "gatuadress",
  sateskommun:    "numerisk kommunkod (INTE kommunnamn) — använd BETWEEN för regioner, se regler nedan",
  "sateslän":     "2-siffrig textkod för län, t.ex. '01' (Stockholm), '14' (Västra Götaland) — INTE länets namn som text. Slå ALDRIG upp med LIKE mot ett ortnamn/länsnamn",
  sni_1_namn:     "primär branschbeskrivning på svenska — sök med ulow(sni_1_namn) LIKE",
  sni_2_namn:     "sekundär branschbeskrivning — sök med ulow(sni_2_namn) LIKE",
  sni_3_namn:     "tertiär branschbeskrivning",
  sni_1:          "primär SNI-branschkod (numerisk) — använd INTE för textsökning, använd sni_1_namn",
  sni_2:          "sekundär SNI-branschkod (numerisk) — använd INTE för textsökning, använd sni_2_namn",
  verksamhet:     "fritext om vad företaget gör — använd LIKE för sökning",
  telefon:        "bolagets telefon",
  email:          "e-postadress",
  webbadress:     "webbplatsadress",
  ar_year:                "senaste bokslutår som finns",
  nettoomsattning:        "senaste kända nettoomsättning i kr — IS NOT NULL betyder att nyckeltal finns för bolaget",
  medelantal_anstallda:   "medelantal anställda",
  arets_resultat:         "årets resultat i kr",
  eget_kapital:           "eget kapital i kr",
  lat:                    "exakt latitud för adressen — finns inte alltid",
  lon:                    "exakt longitud för adressen — finns inte alltid",
  postort_lat:            "latitud för postorten — finns nästan alltid",
  postort_lon:            "longitud för postorten — finns nästan alltid",
  registreringsdatum:     "datum då bolaget registrerades",
  storleksklass_anst:     "storleksklass baserad på antal anställda",
  storleksklass_oms:      "storleksklass baserad på omsättning",
  har_kontakter:          "1 om bolaget har webbscrapad kontaktdata (namngivna kontakter, mailboxar eller sociala länkar), annars 0/NULL — använd för 'scrapad data'/'kontaktdata'",
};

// crm_bolag ligger i en SEPARAT databasfil (mailutskick.db, ATTACHad som
// schema "crm" i query_db) — inte i bolag-tabellen. JOIN:a alltid uttryckligen
// mot crm.crm_bolag ON b.orgnr = crm.crm_bolag.orgnr, aldrig som om kolumnerna
// fanns direkt i bolag.
const CRM_COLUMN_DESCRIPTIONS: Record<string, string> = {
  orgnr:         "organisationsnummer — JOIN:a mot bolag.orgnr",
  orgnamn:       "företagsnamn vid tidpunkten statusen sattes (kan skilja från bolag.orgnamn vid namnbyte, använd normalt bolag.orgnamn i SELECT)",
  status:        "CRM-status för bolaget: 'het' (hett lead), 'kall' (kallt lead), eller 'aterkom' (återkomst senare) — finns ENDAST för bolag användaren taggat, de flesta bolag saknar rad i crm_bolag helt",
  notis:         "fritext-anteckning kopplad till CRM-statusen",
  aterkom_datum: "datum (YYYY-MM-DD) för när en 'aterkom'-status ska följas upp — kan vara förfallet (<= dagens datum) eller i framtiden",
  uppdaterad:    "tidpunkt då CRM-statusen senast ändrades",
};

const CRM_SEARCH_RULES = `
- "Heta"/"het"/"hot leads" = crm.crm_bolag.status = 'het'. "Kalla"/"kall" = status = 'kall'. "Återkomst"/"följa upp senare"/"ska kontaktas igen" = status = 'aterkom'
- "Alla med CRM-status"/"alla taggade bolag"/"bolag jag har markerat i CRM" (utan att ange VILKEN status) = JOIN mot crm.crm_bolag UTAN WHERE-filter på status — resultatet blir alla bolag som finns i crm_bolag oavsett status (het/kall/aterkom)
- CRM-status/notis/återkomstdatum finns INTE i bolag-tabellen — de ligger i en separat tabell crm_bolag (ATTACHad som schema "crm"). JOIN:a ALLTID uttryckligen: ... FROM bolag b JOIN crm.crm_bolag c ON c.orgnr = b.orgnr WHERE c.status = 'het' ...
- "Förfallen återkomst"/"återkomst som passerat" = c.status = 'aterkom' AND c.aterkom_datum <= date('now')
- De flesta bolag har INGEN rad i crm_bolag — använd JOIN (inner) när frågan explicit handlar om CRM-status (resultatet blir bara taggade bolag), men LEFT JOIN om frågan vill visa CRM-status som en extra kolumn bredvid ett vanligt bolag-urval utan att utesluta otaggade bolag
`;

// sateslän lagras som SCB:s 2-siffriga textkod (t.ex. "01"), INTE länets namn
// — bygger regeln direkt från LAN_LIST (samma källa appens egen
// länfilter-dropdown/applyLanFilter använder) så koderna aldrig kan glida isär.
const LAN_CODE_RULE = `- sateslän lagras som en 2-siffrig TEXTKOD, ALDRIG länets namn som text — skriv ALDRIG ulow(sateslän) LIKE '%stockholm%' eller sateslän = 'Stockholms län', det ger alltid 0 träffar. Slå upp rätt kod: ${LAN_LIST.map(l => `"${l.name}" = sateslän = '${l.code}'`).join(", ")}`;

const SEARCH_RULES = `
Regler:
- Kolumnnamn innehåller svenska tecken — kopiera dem EXAKT från schemat. Skriv sateslän (inte sateslAN eller sateslAN), sni_1_namn (inte sni_1_name). Hitta kolumnnamnet i listan ovan och använd det ordagrant
- Använd ulow(kolumn) LIKE '%term%' för ALL textsökning — ulow() hanterar svenska tecken (å,ä,ö). Använd ALDRIG LOWER(), använd ALLTID ulow()
- Regioner är inte postorter — använd sateskommun (numerisk kommunkod) med BETWEEN: Norrland = sateskommun BETWEEN 2200 AND 2599, Skåne = sateskommun BETWEEN 1200 AND 1299, Västra Götaland = sateskommun BETWEEN 1400 AND 1499, Värmland = sateskommun BETWEEN 1700 AND 1799, Dalarna = sateskommun BETWEEN 2000 AND 2099, Gävleborg = sateskommun BETWEEN 2100 AND 2199
${LAN_CODE_RULE}
- sni_1/sni_2/sni_3 är NUMERISKA koder — sök aldrig bransch med dessa; använd sni_1_namn, sni_2_namn med ulow() LIKE
- Om användaren anger en SPECIFIK SNI-kod (t.ex. "SNI 62", "SNI-kod 62010") — sni_1/sni_2/sni_3 lagras som SCB:s fullständiga 5-siffriga kod (t.ex. "62010"), ALDRIG bara "62". Matcha därför med LIKE på kodens PREFIX, inte med likhet, och OR mot alla tre kodkolumner: (sni_1 LIKE '62%' OR sni_2 LIKE '62%' OR sni_3 LIKE '62%'). Om användaren ger en fullständig 5-siffrig kod, använd ändå LIKE med prefix (sni_1 LIKE '62010%') snarare än exakt likhet, eftersom formatering kan variera. Ett bolags bransch kan ligga som sekundär eller tertiär kod även om den inte är primär, och det bolaget ska ändå räknas med
- För verksamhetstyp: sök ALLTID i ALLA fem kolumner med OR: sni_1_namn, sni_2_namn, sni_3_namn, verksamhet, orgnamn — detta är OBLIGATORISKT, hoppa aldrig över verksamhet eller orgnamn även om sni-termerna verkar täcka frågan. Många bolag har branschen BARA i orgnamn eller verksamhet och saknar rätt SNI-kod
- orgform är bolagsform, lagrad som Bolagsverkets kod med -ORGFO-suffix — använd aldrig orgform för att söka bransch. "Enskild firma"/"enskild näringsidkare"/"enskild näringsverksamhet" = orgform = 'E-ORGFO'. "Aktiebolag" = orgform = 'AB-ORGFO'. "Handelsbolag" = orgform = 'HB-ORGFO'. Matcha ALLTID hela koden inkl. -ORGFO-suffix
- reklamsparr är SCB:s råkod, lagrad som TEXT '1'/'2'/tomt — INTE 'J'/'N'. '1' = bolaget tar emot reklam (EJ spärrat). '2' = bolaget har frånsagt sig reklam (spärrat). Tomt/NULL = okänt. "Reklamspärrade"/"har reklamspärr"/"frånsagt sig reklam" = reklamsparr = '2'. "Tar emot reklam"/"ingen reklamspärr" = reklamsparr = '1'
- Använd alltid LIMIT — om antal efterfrågas, använd det antalet, annars LIMIT 200 (kan överskridas av användaren)
- Inkludera ALLTID orgnr i SELECT ÄVEN NÄR användaren explicit bett om en enda annan kolumn — denna regel om att alltid lägga till orgnr vinner ALDRIG över, och går ALDRIG emot, en uttrycklig kolumnbegäran (t.ex. "visa endast kolumn postort"); den bara LÄGGER TILL orgnr som extra kolumn bredvid de begärda, oavsett om det är en eller flera
- bolag har redan kolumnen webbadress — JOIN:a INTE webbplatser-tabellen för webbadress
- bolag har redan kolumnerna nettoomsattning, arets_resultat, eget_kapital — JOIN:a INTE arsredovisningar för dessa, använd direkt från bolag
- JOIN med arsredovisningar ENDAST om användaren specifikt ber om historik eller flera år — då: JOIN (SELECT orgnr, arets_resultat, rakenskapsar_slut FROM arsredovisningar GROUP BY orgnr HAVING rakenskapsar_slut = MAX(rakenskapsar_slut)) AS ar ON ar.orgnr = b.orgnr
- "Med email", "med webbadress", "med telefon" = fältet MÅSTE finnas — lägg ALLTID till både IS NOT NULL och <> '' för dessa fält. Exempel: email IS NOT NULL AND email <> ''. Utan detta filter returneras bolag som saknar email, vilket är fel.
- Vid filtrering på numeriska fält (medelantal_anstallda, nettoomsattning, arets_resultat, eget_kapital) — lägg alltid till IS NOT NULL: t.ex. medelantal_anstallda IS NOT NULL AND medelantal_anstallda > 10
- "Webbyrå" är inte ett SNI-begrepp — sök alltid med BÅDE SNI-termer (dataprogrammering, it-konsult, webbdesign) OCH verksamhet/orgnamn med webb, digital
${CRM_SEARCH_RULES}`;

// aiExpl: table -> column -> description (loaded from ai_expl table in DB)
export type AiExpl = Record<string, Record<string, string>>;

export function buildColumnGuide(schema: Record<string, string[]>, aiExpl: AiExpl = {}): string {
  const lines: string[] = [];
  for (const [table, cols] of Object.entries(schema)) {
    const tableDescs = aiExpl[table] ?? {};
    const fallback = table === "crm_bolag" ? CRM_COLUMN_DESCRIPTIONS : COLUMN_DESCRIPTIONS_FALLBACK;
    const described = cols.filter(c => tableDescs[c] ?? fallback[c]);
    if (described.length === 0) continue;
    // crm_bolag ligger i en separat ATTACHad databas (se CRM_SEARCH_RULES) —
    // visa med schema-prefix så AI:n alltid skriver crm.crm_bolag i JOIN, inte crm_bolag.
    const displayName = table === "crm_bolag" ? "crm.crm_bolag" : table;
    lines.push(`Kolumner i ${displayName}:`);
    for (const col of described) {
      const desc = tableDescs[col] ?? fallback[col];
      lines.push(`  ${col.padEnd(28)} = ${desc}`);
    }
  }
  return lines.join("\n");
}

export const APP_HELP_TEXT = `Företagsdatabasen – Desktop

1. SQL-läge (standard)
Skriv vad du letar efter på vanlig svenska — AI omvandlar det till en SQL-fråga och kör den direkt. Du chattar inte, du söker. Det handlar om att hitta rätt bolag snabbt.
Exempel:
  "taxi stockholm med email"         → taxibolag i Stockholm där e-postfältet inte är tomt
  "restauranger göteborg 50 st"      → 50 restauranger i Göteborg
  "it-konsulter norrland med webb"   → IT-konsulter i norra Sverige med webbadress
  "bilverkstäder över 10 anställda"  → verkstäder med minst 10 anställda enligt nyckeltalen
Växla läge med ctrl+space.

2. Chat-läge
Ställ frågor och för en dialog med AI:n. Bra för att utforska datan, förstå resultat eller förfina en sökning.
  "Vilka branscher finns i databasen?"
  "Hur kan jag filtrera på omsättning?"
  "Förfina min senaste sökning — lägg till att de ska ha telefon"
AI:n känner till din aktiva sökning och kan bygga vidare på den. Svaret innehåller ofta ett SQL-förslag du kör direkt med knappen "Kör AI:s förslag".

3. Brevsäckar & mailutskick
När du har ett sökresultat kan du spara markerade rader (eller hela resultatet) i en brevsäck via Åtgärder-menyn. En brevsäck är en namngiven lista med bolag du vill nå.
Utskick-fliken i Utskick-menyn låter dig:
  • Skapa en e-postmall (ämne + brödtext)
  • Koppla mallen till en brevsäck
  • Skicka till alla bolag i säcken som har e-postadress
Utskicken går via SMTP — du konfigurerar din e-postserver under Inställningar → Utskick. Historik och status sparas lokalt.

4. Karta
Bolag med koordinater (lat/lon) kan visas på karta via Karta-menyn. Nästan alla bolag har minst ortkoordinater.
  • Visa resultat – plottar hela ditt sökresultat som punkter på kartan.
  • Visa markerade – visa bara de rader du markerat i tabellen.
  • Rutt – klicka på ett bolag på kartan för att lägga till det i en rutt. Appen beräknar körordning och visar rutten på kartan — praktiskt för säljbesök.
  • Kartsökning – rita en polygon direkt på kartan för att avgränsa ett geografiskt område. Sökningen returnerar alla bolag inom det inritade området, oavsett vad som stod i sökfältet.

5. Resultat & markering
  • Klicka på en rad eller kryssrutan för att markera. Shift+klick markerar ett intervall. Dra i kryssrutan för att markera flera snabbt.
  • Dubbelklicka på en cell för att kopiera värdet.
  • Högerklicka för fler alternativ (öppna webbadress, kopiera, exportera m.m.).`;

export function buildChatPrompt(
  schema: Record<string, string[]>,
  question: string,
  aiExpl: AiExpl = {},
  currentSql = "",
  history: { question: string; answer: string }[] = [],
  showSqlEditor = false
): string {
  const columnGuide = buildColumnGuide(schema, aiExpl);
  const schemaText = Object.entries(schema)
    .map(([t, cols]) => `${t} (${cols.join(", ")})`)
    .join("\n");

  const sqlContext = currentSql.trim()
    ? `\nAktiv SQL-fråga i editorn:\n${currentSql.trim()}\n`
    : "";

  const historyText = history.length > 0
    ? "\nTidigare i konversationen:\n" +
      history.map(m => `Användare: ${m.question}\nAssistent: ${m.answer}`).join("\n\n") + "\n"
    : "";

  const sokRunHint = `Om ditt förslag kan uttryckas som en vanlig textsökning i sökfältet (samma sökfält som SQL-läget omvandlar till en fråga — ord, ort, antal, "med email"/"med telefon"/"med webbadress"/"med karta" osv.), avsluta ALLTID förslaget med EXAKT den frasen användaren ska skriva i ett \`\`\`sok kodblock — bara frasen, inget annat i blocket, ingen förklaring inuti blocket. Varje \`\`\`sok-block får automatiskt en "Kör sökning"-knapp direkt efter det i gränssnittet, som skriver in frasen i sökfältet och kör den — nämn det kort. Om du ger FLERA olika förslag i samma svar, avsluta VARJE förslag med sitt EGET \`\`\`sok-block.
Om förslaget INTE kan uttryckas som en textsökning (t.ex. kräver JOIN mot crm_bolag, GROUP BY, eller annat sökfältet inte klarar), visa SQL i ett \`\`\`sql kodblock istället — men detta är ENDAST för visning/kopiering, det finns INGEN körknapp för \`\`\`sql-block i chatten. Nämn att de kan kopiera koden till SQL-editorn om den är öppen. Blanda aldrig \`\`\`sok och \`\`\`sql för samma förslag — varje förslag är EN av dem, aldrig båda.`;

  const refineHint = `VIKTIGT — om användaren frågar hur de kan förbättra, förfina eller bygga vidare på sin sökning (även om frågan innehåller tekniska ord som kolumnnamn, t.ex. "lat/lon"), svara ALLTID i denna ordning och hoppa ALDRIG över steg 1:
1. Först i klartext: vilka ord eller fraser de kan lägga till direkt i sökfältet för att uppnå samma sak utan SQL — t.ex. en ort, ett antal, "med email"/"med telefon"/"med webbadress"/"med karta" (ger bolag med koordinater för Karta-menyn).
2. Avsluta sedan med EXAKT den föreslagna frasen i ett \`\`\`sok kodblock (se regeln om kodblock nedan) — det ger en klickbar "Kör sökning"-knapp.
Exempel: frågar användaren "hur får jag med lat/lon på min frisörsökning?" ska du svara ungefär "Lägg till 'med karta' i sökfältet, t.ex. 'frisör stockholm med karta' — det ger bolag med koordinater som kan visas på Karta-menyn." och SEDAN visa \`\`\`sok\nfrisör stockholm med karta\n\`\`\`.`;

  return `Du är en hjälpassistent inbyggd i en svensk företagsdatabas-app. Du får BARA svara på frågor som rör databasen, dess data, eller hur appen fungerar. Om användaren frågar om något annat ska du artigt förklara att du bara kan hjälpa till med företagsdatabasen.

Svara på svenska med klartext.
${refineHint}
${sokRunHint}

Tabeller:
${schemaText}

Kolumnbeskrivningar:
${columnGuide}

Viktiga fakta om databasen:
- Kolumnnamnen är på svenska — referera alltid till dem EXAKT som de stavas i schemat ovan (t.ex. "telefon", INTE "phone" eller "telefonnummer")
- Kolumnerna telefon, email, webbadress, nettoomsattning, arets_resultat, eget_kapital finns DIREKT i bolag-tabellen — ingen JOIN behövs
- JOIN med arsredovisningar behövs BARA om användaren vill ha historik för flera år
- Sök text med ulow(kolumn) LIKE — aldrig LOWER()
- reklamsparr är SCB:s råkod ('1'/'2'/tomt, INTE 'J'/'N'): '1' = tar emot reklam (ej spärrat), '2' = har frånsagt sig reklam (spärrat)
${sqlContext}${historyText}
Användare: ${question}`;
}

// Rå rad från sni_synonymer-tabellen (kopierad in i exporten från Postgres,
// se db/db_export.go writeSniSynonyms i foretagsregistret-repot). synonymer
// är en ";"-separerad sträng, t.ex. "elbolag;strömbolag;kraftbolag".
export type SniSynonymRow = { kod: string; benamning: string; synonymer: string };

export type SniMatch = { kod: string; benamning: string; matchedTerm: string };

// Matchar användarens sökord mot SNI-synonymlistan (vardagsord→SNI-kod, se
// foretagsregistret-dev-skillens sni-synonym-generation.md) och returnerar
// de bästa kandidat-koderna som hint åt AI:n — ersätter INTE AI:ns egen
// branschtolkning, bara ett tips. Enkel substräng-matchning: frågan (eller
// ett ord i den) måste innehålla en synonym, eller en synonym måste
// innehålla ett ord i frågan (minst 4 tecken för att undvika brus på
// korta/generiska ord). Max maxResults träffar, inga dubbletter av kod.
export function matchSniSynonyms(
  question: string,
  rows: SniSynonymRow[],
  maxResults: number = 5
): SniMatch[] {
  const q = question.toLowerCase();
  const qWords = q.split(/[^a-zåäö0-9]+/i).filter(w => w.length >= 4);
  const hits: SniMatch[] = [];
  for (const row of rows) {
    const synonyms = row.synonymer.split(";").map(s => s.trim()).filter(Boolean);
    let matched: string | null = null;
    for (const syn of synonyms) {
      const synLower = syn.toLowerCase();
      if (synLower.length < 4) continue;
      // Helord-matchning, INTE godtycklig substräng — en tidigare version
      // matchade "elbolag" mot "spelbolag" eftersom "spelbolag" råkar
      // innehålla bokstäverna "elbolag" mitt i ordet (s-p-ELBOLAG). Samma
      // magnet-ords-buggklass som sni/match.go dokumenterar (t.ex. "uran"
      // i "restaurang") — tokenisera synonymen till ord och kräv att ETT
      // av dess ord är EXAKT lika med ett ord i frågan, aldrig en
      // delsträngsträff mitt i ett annat ord.
      const synWords = synLower.split(/[^a-zåäö0-9]+/i).filter(w => w.length >= 4);
      if (synWords.some(sw => qWords.includes(sw))) { matched = syn; break; }
    }
    if (matched) {
      hits.push({ kod: row.kod, benamning: row.benamning, matchedTerm: matched });
      if (hits.length >= maxResults) break;
    }
  }
  return hits;
}

// Bygger den hint-text som skickas med i SQL-prompten när matchSniSynonyms
// hittat kandidater — en separat funktion så SearchArea.svelte kan logga
// EXAKT samma sträng till debug-konsolen som faktiskt skickas till AI:n.
export function buildSniHint(matches: SniMatch[]): string {
  if (matches.length === 0) return "";
  const lines = matches.map(m => `${m.kod} (${m.benamning}) — matchade "${m.matchedTerm}"`);
  return `\nKandidat-SNI-koder baserat på branschtermer i frågan (hjälpmedel, inte tvingande — bedöm själv om de är relevanta för frågan):\n${lines.join("\n")}\n`;
}

export function buildSmartPrompt(
  schema: Record<string, string[]>,
  question: string,
  aiExpl: AiExpl = {},
  limit: number = 200,
  sniHint: string = ""
): string {
  const columnGuide = buildColumnGuide(schema, aiExpl);
  const schemaText = Object.entries(schema)
    .map(([t, cols]) => `${t} (${cols.join(", ")})`)
    .join("\n");

  return `Du är en SQL-expert för en svensk företagsdatabas i SQLite. Generera ENDAST en giltig SQL-fråga — inga förklaringar, ingen markdown, inget kodblock.
${sniHint}
Viktiga regler:
- Använd ulow(kolumn) LIKE '%term%' för ALL textsökning (hanterar svenska tecken å,ä,ö) — aldrig LOWER()
- För verksamhetstyp: sök i sni_1_namn, sni_2_namn, sni_3_namn, verksamhet, orgnamn med OR
- Om användaren anger en SPECIFIK SNI-kod (t.ex. "SNI 62", "SNI-kod 62010") — sni_1/sni_2/sni_3 lagras som SCB:s fullständiga 5-siffriga kod (t.ex. "62010"), ALDRIG bara "62". Matcha därför med LIKE på kodens PREFIX, inte med likhet, och OR mot alla tre kodkolumner: (sni_1 LIKE '62%' OR sni_2 LIKE '62%' OR sni_3 LIKE '62%'). Om användaren ger en fullständig 5-siffrig kod, använd ändå LIKE med prefix (sni_1 LIKE '62010%') snarare än exakt likhet, eftersom formatering kan variera. Ett bolags bransch kan ligga som sekundär eller tertiär kod även om den inte är primär, och det bolaget ska ändå räknas med
- Vardagsord som "verkstad", "butik", "byrå" söks i verksamhet och orgnamn — inte i sni-kolumner
- "Med email/telefon/webbadress" = IS NOT NULL AND <> ''
- "Med nyckeltal" = nettoomsattning IS NOT NULL
- "Scrapad data"/"kontaktdata"/"scrapad kontaktdata"/"har kontakter" syftar på kolumnen har_kontakter (1 = bolaget har webbscrapade kontakter: namngivna personer, mailboxar eller sociala länkar) — filtrera med har_kontakter = 1. Blanda ALDRIG ihop detta med webbadress/email/telefon IS NOT NULL, det är en annan, mer specifik datakälla
- orgform är bolagsform, lagrad som Bolagsverkets kod med -ORGFO-suffix. "Enskild firma"/"enskild näringsidkare"/"enskild näringsverksamhet" = orgform = 'E-ORGFO'. "Aktiebolag" = orgform = 'AB-ORGFO'. "Handelsbolag" = orgform = 'HB-ORGFO'. "Kommanditbolag" = orgform = 'KB-ORGFO'. "Bostadsrättsförening" = orgform = 'BRF-ORGFO'. "Ekonomisk förening" = orgform = 'EK-ORGFO'. Matcha ALLTID hela koden inkl. -ORGFO-suffix, ALDRIG bara 'E' eller 'AB' — använd aldrig orgform för att söka bransch
- reklamsparr är SCB:s råkod, lagrad som TEXT '1'/'2'/tomt — INTE 'J'/'N'. '1' = bolaget tar emot reklam (EJ spärrat). '2' = bolaget har frånsagt sig reklam (spärrat). Tomt/NULL = okänt. "Reklamspärrade"/"har reklamspärr"/"frånsagt sig reklam" = reklamsparr = '2'. "Tar emot reklam"/"ingen reklamspärr" = reklamsparr = '1'
${LAN_CODE_RULE}
${CRM_SEARCH_RULES}- Använd alltid LIMIT — om antal efterfrågas använd det antalet, annars LIMIT ${limit}
- Inkludera ALLTID orgnr i SELECT ÄVEN NÄR användaren explicit bett om en enda annan kolumn — denna regel om att alltid lägga till orgnr vinner ALDRIG över, och går ALDRIG emot, en uttrycklig kolumnbegäran; den bara LÄGGER TILL orgnr som extra kolumn bredvid de begärda. T.ex. "visa endast kolumn postort" → SELECT orgnr, postort (inte SELECT *, inte bara SELECT postort)
- Använd INTE tabellalias (FROM bolag b) om det inte finns en JOIN — referera direkt till kolumnnamn
- Om alias används: ulow() omsluter kolumnen, INTE aliset — skriv ulow(b.postort), ALDRIG b.ulow(postort)
- Använd ALLTID SELECT * som standard — visa ALLA kolumner. Filterfraser som "med email"/"med telefon"/"med webbadress"/"med nyckeltal" är ENDAST filter (WHERE-villkor), de är ALDRIG en instruktion att begränsa vilka kolumner som visas. Välj bara ut specifika kolumner (SELECT orgnr, kolumn1, ...) om användaren UTTRYCKLIGEN ber om just de kolumnerna, t.ex. "bara namn och email", "visa organisationsnummer, namn och webb", "visa endast kolumn postort" eller "endast kolumn antal anställda" — detta gäller ÄVEN om användaren ber om EN enda kolumn, inte bara flera

${columnGuide}

Tabeller:
${schemaText}

Exempel:
Fråga: taxi i karlstad
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND (ulow(sni_1_namn) LIKE '%taxi%' OR ulow(sni_2_namn) LIKE '%taxi%' OR ulow(sni_3_namn) LIKE '%taxi%' OR ulow(verksamhet) LIKE '%taxi%' OR ulow(orgnamn) LIKE '%taxi%') LIMIT ${limit};

Fråga: enskild firma taxi karlstad
SQL: SELECT * FROM bolag WHERE orgform = 'E-ORGFO' AND ulow(postort) LIKE '%karlstad%' AND (ulow(sni_1_namn) LIKE '%taxi%' OR ulow(sni_2_namn) LIKE '%taxi%' OR ulow(sni_3_namn) LIKE '%taxi%' OR ulow(verksamhet) LIKE '%taxi%' OR ulow(orgnamn) LIKE '%taxi%') LIMIT ${limit};

Fråga: verkstad i stockholm med nyckeltal
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND (ulow(verksamhet) LIKE '%verkstad%' OR ulow(orgnamn) LIKE '%verkstad%') AND nettoomsattning IS NOT NULL LIMIT ${limit};

Fråga: restauranger i göteborg med email
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%göteborg%' AND email IS NOT NULL AND email <> '' AND (ulow(sni_1_namn) LIKE '%restaurang%' OR ulow(sni_2_namn) LIKE '%restaurang%' OR ulow(sni_3_namn) LIKE '%restaurang%' OR ulow(verksamhet) LIKE '%restaurang%' OR ulow(orgnamn) LIKE '%restaurang%') LIMIT ${limit};

Fråga: bolag med scrapad data
SQL: SELECT * FROM bolag WHERE har_kontakter = 1 LIMIT ${limit};

Fråga: bolag med SNI-kod 62 i karlstad
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND (sni_1 LIKE '62%' OR sni_2 LIKE '62%' OR sni_3 LIKE '62%') LIMIT ${limit};

Fråga: sni 62 i karlstad med 2-4 anställda visa endast kolumn postort
SQL: SELECT orgnr, postort FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND (sni_1 LIKE '62%' OR sni_2 LIKE '62%' OR sni_3 LIKE '62%') AND medelantal_anstallda >= 2 AND medelantal_anstallda <= 4 LIMIT ${limit};

Fråga: heta leads i stockholm
SQL: SELECT b.* FROM bolag b JOIN crm.crm_bolag c ON c.orgnr = b.orgnr WHERE c.status = 'het' AND ulow(b.postort) LIKE '%stockholm%' LIMIT ${limit};

Fråga: bolag jag ska återkomma till som är förfallna
SQL: SELECT b.*, c.notis, c.aterkom_datum FROM bolag b JOIN crm.crm_bolag c ON c.orgnr = b.orgnr WHERE c.status = 'aterkom' AND c.aterkom_datum <= date('now') LIMIT ${limit};

Fråga: visa alla med crm status
SQL: SELECT b.*, c.status, c.notis, c.aterkom_datum FROM bolag b JOIN crm.crm_bolag c ON c.orgnr = b.orgnr LIMIT ${limit};

Fråga: it-konsulter i norrland med historik per år
SQL: SELECT b.orgnr, b.orgnamn, ar.rakenskapsar_slut, ar.nettoomsattning FROM bolag b JOIN arsredovisningar ar ON ar.orgnr = b.orgnr WHERE ulow(b.postort) LIKE '%norrland%' AND (ulow(b.sni_1_namn) LIKE '%it-konsult%' OR ulow(b.verksamhet) LIKE '%it-konsult%') ORDER BY b.orgnr, ar.rakenskapsar_slut DESC LIMIT ${limit};

Fråga: ${question}

SQL:`;
}

export function buildPrompt(
  schema: Record<string, string[]>,
  question: string,
  aiExpl: AiExpl = {}
): string {
  const columnGuide = buildColumnGuide(schema, aiExpl);
  const schemaText = Object.entries(schema)
    .map(([t, cols]) => `${t} (${cols.join(", ")})`)
    .join("\n");

  return `Du är en SQL-expert för en svensk företagsdatabas i SQLite. Generera ENDAST en giltig SQL-fråga — inga förklaringar, ingen markdown, inget kodblock.
${SEARCH_RULES}
Använd ENDAST kolumnnamn som finns i schemat nedan.
${columnGuide}

Tabeller:
${schemaText}

Exempel:
Fråga: byggföretag från norrland
SQL: SELECT * FROM bolag WHERE sateskommun BETWEEN 2200 AND 2599 AND (ulow(sni_1_namn) LIKE '%bygg%' OR ulow(sni_2_namn) LIKE '%bygg%' OR ulow(sni_3_namn) LIKE '%bygg%' OR ulow(verksamhet) LIKE '%bygg%' OR ulow(orgnamn) LIKE '%bygg%') LIMIT 200;

Fråga: taxi i stockholm
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND (ulow(sni_1_namn) LIKE '%taxi%' OR ulow(sni_2_namn) LIKE '%taxi%' OR ulow(sni_3_namn) LIKE '%taxi%' OR ulow(verksamhet) LIKE '%taxi%' OR ulow(orgnamn) LIKE '%taxi%') LIMIT 200;

Fråga: ge mig 5 taxibolag från stockholm
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND (ulow(sni_1_namn) LIKE '%taxi%' OR ulow(sni_2_namn) LIKE '%taxi%' OR ulow(sni_3_namn) LIKE '%taxi%' OR ulow(verksamhet) LIKE '%taxi%' OR ulow(orgnamn) LIKE '%taxi%') LIMIT 5;

Fråga: visa 10 bolag från göteborg
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%göteborg%' LIMIT 10;

Fråga: bolag från göteborg
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%göteborg%' LIMIT 200;

Fråga: sushi restaurang göteborg
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%göteborg%' AND (ulow(sni_1_namn) LIKE '%restaurang%' OR ulow(sni_2_namn) LIKE '%restaurang%' OR ulow(sni_3_namn) LIKE '%restaurang%' OR ulow(verksamhet) LIKE '%sushi%' OR ulow(orgnamn) LIKE '%sushi%') LIMIT 200;

Fråga: bilverkstad i karlstad
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND (ulow(sni_1_namn) LIKE '%bilverkstad%' OR ulow(sni_1_namn) LIKE '%fordonsreparation%' OR ulow(sni_2_namn) LIKE '%bilverkstad%' OR ulow(sni_3_namn) LIKE '%bilverkstad%' OR ulow(verksamhet) LIKE '%bilverkstad%' OR ulow(orgnamn) LIKE '%bil%') LIMIT 200;

Fråga: webbyråer i karlstad med organisationsnummer, namn, webb och årsresultat
SQL: SELECT orgnr, orgnamn, webbadress, arets_resultat FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND (ulow(sni_1_namn) LIKE '%webbyrå%' OR ulow(sni_1_namn) LIKE '%dataprogrammering%' OR ulow(sni_1_namn) LIKE '%it-konsult%' OR ulow(sni_2_namn) LIKE '%webbyrå%' OR ulow(sni_2_namn) LIKE '%dataprogrammering%' OR ulow(verksamhet) LIKE '%webbyrå%' OR ulow(verksamhet) LIKE '%webb%' OR ulow(orgnamn) LIKE '%webbyrå%' OR ulow(orgnamn) LIKE '%webb%') LIMIT 200;

Fråga: 10 webbyråer från stockholm med fler än 10 anställda
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND (ulow(sni_1_namn) LIKE '%webbyrå%' OR ulow(sni_1_namn) LIKE '%dataprogrammering%' OR ulow(sni_1_namn) LIKE '%it-konsult%' OR ulow(sni_2_namn) LIKE '%webbyrå%' OR ulow(sni_2_namn) LIKE '%dataprogrammering%' OR ulow(verksamhet) LIKE '%webbyrå%' OR ulow(verksamhet) LIKE '%webb%' OR ulow(orgnamn) LIKE '%webbyrå%' OR ulow(orgnamn) LIKE '%webb%') AND medelantal_anstallda IS NOT NULL AND medelantal_anstallda > 10 LIMIT 10;

Fråga: bolag i örebro med nyckeltal
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%örebro%' AND nettoomsattning IS NOT NULL LIMIT 200;

Fråga: verkstad med nyckeltal 3st
SQL: SELECT * FROM bolag WHERE (ulow(verksamhet) LIKE '%verkstad%' OR ulow(orgnamn) LIKE '%verkstad%') AND nettoomsattning IS NOT NULL LIMIT 3;

Fråga: aktiebolag i stockholms län med omsättning över 10 miljoner
SQL: SELECT orgnr, orgnamn, sni_1_namn, nettoomsattning, medelantal_anstallda FROM bolag WHERE aktiv = 1 AND orgform = 'AB-ORGFO' AND sateslän = '01' AND nettoomsattning IS NOT NULL AND nettoomsattning > 10000000 ORDER BY nettoomsattning DESC LIMIT 200;

Fråga: enskild firma taxi karlstad
SQL: SELECT * FROM bolag WHERE orgform = 'E-ORGFO' AND ulow(postort) LIKE '%karlstad%' AND (ulow(sni_1_namn) LIKE '%taxi%' OR ulow(sni_2_namn) LIKE '%taxi%' OR ulow(sni_3_namn) LIKE '%taxi%' OR ulow(verksamhet) LIKE '%taxi%' OR ulow(orgnamn) LIKE '%taxi%') LIMIT 200;

Fråga: visa bolag i örebro på karta
SQL: SELECT orgnr, orgnamn, postort, gatuadress, lat, lon, postort_lat, postort_lon FROM bolag WHERE ulow(postort) LIKE '%örebro%' LIMIT 200;

Fråga: restauranger i stockholm på karta
SQL: SELECT orgnr, orgnamn, postort, gatuadress, lat, lon, postort_lat, postort_lon FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND (ulow(sni_1_namn) LIKE '%restaurang%' OR ulow(sni_2_namn) LIKE '%restaurang%' OR ulow(verksamhet) LIKE '%restaurang%') LIMIT 200;

Fråga: 50 bolag från stockholm med webbadress
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND webbadress IS NOT NULL AND webbadress <> '' LIMIT 50;

Fråga: restauranger i göteborg med telefon och webbadress
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%göteborg%' AND telefon IS NOT NULL AND telefon <> '' AND webbadress IS NOT NULL AND webbadress <> '' AND (ulow(sni_1_namn) LIKE '%restaurang%' OR ulow(sni_2_namn) LIKE '%restaurang%') LIMIT 200;

Fråga: bolag med email
SQL: SELECT * FROM bolag WHERE email IS NOT NULL AND email <> '' LIMIT 200;

Fråga: bad karlstad bara orgnr och namn och email
SQL: SELECT orgnr, orgnamn, email FROM bolag WHERE ulow(postort) LIKE '%karlstad%' AND email IS NOT NULL AND email <> '' AND (ulow(sni_1_namn) LIKE '%bad%' OR ulow(sni_2_namn) LIKE '%bad%' OR ulow(sni_3_namn) LIKE '%bad%' OR ulow(verksamhet) LIKE '%bad%' OR ulow(orgnamn) LIKE '%bad%') LIMIT 200;


Fråga: restauranger i stockholm med email
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND email IS NOT NULL AND email <> '' AND (ulow(sni_1_namn) LIKE '%restaurang%' OR ulow(sni_2_namn) LIKE '%restaurang%' OR ulow(sni_3_namn) LIKE '%restaurang%' OR ulow(verksamhet) LIKE '%restaurang%' OR ulow(orgnamn) LIKE '%restaurang%') LIMIT 200;

Fråga: bolag i stockholm med email, bara gmail-adresser, sortera på namn
SQL: SELECT * FROM bolag WHERE ulow(postort) LIKE '%stockholm%' AND email IS NOT NULL AND email <> '' AND LOWER(email) LIKE '%@gmail.com' ORDER BY orgnamn LIMIT 200;

Fråga: it-konsulter i stockholm med historisk omsättning per år
SQL: SELECT b.orgnr, b.orgnamn, ar.rakenskapsar_slut, ar.nettoomsattning FROM bolag b JOIN arsredovisningar ar ON ar.orgnr = b.orgnr WHERE ulow(b.postort) LIKE '%stockholm%' AND (ulow(b.sni_1_namn) LIKE '%it-konsult%' OR ulow(b.sni_2_namn) LIKE '%it-konsult%' OR ulow(b.verksamhet) LIKE '%it-konsult%') ORDER BY b.orgnr, ar.rakenskapsar_slut DESC LIMIT 200;

Fråga: vilka kolumner har bolag
SQL: SELECT name, type FROM pragma_table_info('bolag');

Fråga: vilka kolumner finns i arsredovisningar
SQL: SELECT name, type FROM pragma_table_info('arsredovisningar');

Fråga: vilka tabeller finns
SQL: SELECT name FROM sqlite_master WHERE type='table' ORDER BY name;

Fråga: ${question}

SQL:`;
}
