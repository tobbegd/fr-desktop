// Globalt hjälpläge: när aktivt visas numrerade badges med tooltips ovanpå
// huvudelementen i appen (se HelpPoint.svelte). Avstängt (default efter
// första gången) renderas ingenting extra — ingen prestandakostnad.
let _active = $state(false);

export const helpMode = {
  get active() { return _active; },
  set active(v: boolean) { _active = v; },
  toggle() { _active = !_active; },
};
