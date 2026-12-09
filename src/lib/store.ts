import { Store } from "@tauri-apps/plugin-store";

let _store: Store | null = null;

async function getStore(): Promise<Store> {
  if (!_store) _store = await Store.load("prefs.json");
  return _store;
}

export interface Prefs {
  serverUrl: string;
  apiKey: string;
  email: string;
  tier: string;
  launchCount: number;
  dbEtag: string;
  dbSha256: string;
  dbPath: string;
  dbExportDate: string;
  offlineLogins: number;
  claudeModel: string;
  aiBackend: string;
  debugConsole: boolean;
  debugAi: boolean;
  smtpHost: string;
  smtpPort: number;
  smtpEncryption: string;
  smtpUsername: string;
  smtpPassword: string;
  smtpFromName: string;
  smtpFromEmail: string;
  smtpReplyTo: string;
  tableFontSize: number;
  editorFontSize: number;
  collapseSearch: boolean;
  pendingAiCalls: number;
  columnMode: "kompakt" | "standard" | "alla";
  helpSeen: boolean;
}

const defaults: Prefs = {
  serverUrl: "",
  apiKey: "",
  email: "",
  tier: "",
  launchCount: 0,
  dbEtag: "",
  dbSha256: "",
  dbPath: "",
  dbExportDate: "",
  offlineLogins: 0,
  claudeModel: "claude-haiku-4-5",
  aiBackend: "claude",
  debugConsole: false,
  debugAi: false,
  smtpHost: "",
  smtpPort: 587,
  smtpEncryption: "starttls",
  smtpUsername: "",
  smtpPassword: "",
  smtpFromName: "",
  smtpFromEmail: "",
  smtpReplyTo: "",
  tableFontSize: 12,
  editorFontSize: 14,
  collapseSearch: true,
  pendingAiCalls: 0,
  columnMode: "kompakt",
  helpSeen: false,
};

export async function loadPrefs(): Promise<Prefs> {
  const store = await getStore();
  const prefs: Prefs = { ...defaults };
  for (const key of Object.keys(defaults) as (keyof Prefs)[]) {
    const val = await store.get<Prefs[typeof key]>(key);
    if (val !== null && val !== undefined) (prefs as any)[key] = val;
  }
  return prefs;
}

export async function incrementPendingAiCalls(): Promise<void> {
  const store = await getStore();
  const current = (await store.get<number>("pendingAiCalls")) ?? 0;
  await store.set("pendingAiCalls", current + 1);
  await store.save();
}

export async function savePrefs(prefs: Partial<Prefs>): Promise<void> {
  const store = await getStore();
  for (const [key, val] of Object.entries(prefs)) {
    await store.set(key, val);
  }
  await store.save();
}
