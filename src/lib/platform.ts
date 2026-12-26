// Mac-detektering för att visa ⌘ istället för Ctrl i kortkommando-etiketter,
// och för att låta Cmd (metaKey) fungera som modifierare i keydown-handlers
// på samma sätt som Ctrl gör på Windows/Linux.
export const isMac =
  typeof navigator !== "undefined" && /Mac/i.test(navigator.platform ?? navigator.userAgent ?? "");

// Byt ut "Ctrl" mot "⌘" i en kortkommando-etikett när appen körs på Mac.
export function shortcutLabel(label: string): string {
  return isMac ? label.replace(/Ctrl/g, "⌘") : label;
}

// Mod-modifieraren för det aktuella OS:et: Cmd på Mac, Ctrl annars.
export function modKey(e: KeyboardEvent): boolean {
  return isMac ? e.metaKey : e.ctrlKey;
}
