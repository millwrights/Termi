// Shortcuts pressed in Termi, as running counts. The bindings come along because the agents
// window holds key focus while it is open, so Termi cannot see the press that should hide it.
export type Binding = { chars: string[]; mods: number };
export type Commands = { agents: number; anywhere: number; run: number; awake: number; keys: { agents: Binding[]; awake: Binding[] } };

export const noCommands: Commands = { agents: 0, anywhere: 0, run: 0, awake: 0, keys: { agents: [], awake: [] } };

// AppKit ⇧ ⌃ ⌥ ⌘. Caps lock, function and device-specific bits are ignored.
const modifierMask = (1 << 17) | (1 << 18) | (1 << 19) | (1 << 20);

export function parseCommands(text: string): Commands {
  const data = JSON.parse(text);
  const count = (value: unknown) => Number.isSafeInteger(value) && (value as number) >= 0;
  const bindings = (value: unknown) => Array.isArray(value) && value.every(binding => binding
    && Array.isArray(binding.chars) && binding.chars.every((char: unknown) => typeof char === 'string' && char.length > 0)
    && count(binding.mods));
  if (!data || !count(data.agents) || !count(data.anywhere) || !count(data.run) || !count(data.awake) || !bindings(data.keys?.agents) || !bindings(data.keys?.awake)) {
    throw new Error('Invalid commands');
  }
  return data;
}

// Counts survive a missed read. Two presses between reads cancel out, as they should.
export function toggled(before: number, after: number): boolean {
  return after > before && (after - before) % 2 === 1;
}

export function pressed(bindings: Binding[], char: string, modifiers: number): boolean {
  return bindings.some(binding => binding.mods === (modifiers & modifierMask) && binding.chars.includes(char));
}
