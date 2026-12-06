// Which asks of the status view may speak. The ones a person made (the key, a button, a click)
// say so when no spellbook runs in the folder; the ones the view made itself (it came on screen,
// a save, the server starting) stay silent, since the server may only be starting.
export type AskedBy = 'person' | 'view';

// saysNoServer says whether an ask with no server to send to shows the warning.
export function saysNoServer(by: AskedBy): boolean {
  return by === 'person';
}
