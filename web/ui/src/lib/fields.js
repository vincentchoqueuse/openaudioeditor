// fields.js — what the typed fields of the panels share: Enter commits (the field loses the focus, so its change
// handler runs once, as when it is left).
export const blurOnEnter = (e) => { if (e.key === 'Enter') e.target.blur(); };
