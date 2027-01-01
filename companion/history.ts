// Commands run from the bar, newest last. Memory only: they may hold secrets.
export function createHistory(limit = 100) {
  let entries: string[] = [];
  let at = 0;
  let draft = '';
  return {
    add(command: string) {
      entries = [...entries.filter(entry => entry !== command), command].slice(-limit);
      at = entries.length;
      draft = '';
    },
    // The unfinished text comes back after the newest entry.
    move(step: -1 | 1, current: string): string {
      if (at === entries.length) draft = current;
      at = Math.max(0, Math.min(entries.length, at + step));
      return entries[at] ?? draft;
    },
    reset() { at = entries.length; draft = ''; },
  };
}
