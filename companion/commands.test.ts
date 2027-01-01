import { expect, test } from 'bun:test';
import { noCommands, parseCommands, pressed, toggled } from './commands';

const command = 1 << 20, shift = 1 << 17, capsLock = 1 << 16;

test('counts toggle once per odd number of new presses', () => {
  expect(toggled(0, 0)).toBe(false);
  expect(toggled(0, 1)).toBe(true);
  expect(toggled(1, 3)).toBe(false);
  expect(toggled(1, 4)).toBe(true);
  expect(toggled(4, 1)).toBe(false);
});

test('bindings match modifiers exactly and ignore caps lock', () => {
  const bindings = [{ chars: ['j', 'J'], mods: command }];
  expect(pressed(bindings, 'j', command)).toBe(true);
  expect(pressed(bindings, 'J', command | capsLock)).toBe(true);
  expect(pressed(bindings, 'j', command | shift)).toBe(false);
  expect(pressed(bindings, 'j', 0)).toBe(false);
  expect(pressed(bindings, 'k', command)).toBe(false);
  expect(pressed([], 'j', command)).toBe(false);
});

test('partial and malformed command files are rejected', () => {
  expect(parseCommands(JSON.stringify(noCommands))).toEqual(noCommands);
  for (const invalid of ['', 'null', '{}', '{"agents":1}', '{"agents":0,"awake":0,"keys":{"agents":[],"awake":[]}}', '{"agents":0,"anywhere":0,"awake":0,"keys":{"agents":[],"awake":[]}}', '{"agents":-1,"anywhere":0,"run":0,"awake":0,"keys":{"agents":[],"awake":[]}}',
    '{"agents":0,"anywhere":0,"run":0,"awake":0,"keys":{"agents":[{"chars":"j","mods":0}],"awake":[]}}']) {
    expect(() => parseCommands(invalid)).toThrow();
  }
});
