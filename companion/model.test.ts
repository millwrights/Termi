import { describe, expect, test } from 'bun:test';
import { caffeinateArguments, remaining, startsExpanded } from './model';

test('ordinary and preview launches collapse unless expansion is explicitly requested', () => {
  for (const flags of [[], ['--preview'], ['--live-preview'], ['--preview', '--review']]) {
    expect(startsExpanded(flags)).toBe(false);
  }
  expect(startsExpanded(['--preview', '--expanded'])).toBe(true);
});

describe('awake sessions', () => {
  test('binds indefinite and timed assertions to companion lifetime', () => {
    expect(caffeinateArguments(123)).toEqual(['-di', '-w', '123']);
    expect(caffeinateArguments(123, 25)).toEqual(['-di', '-w', '123', '-t', '1500']);
    expect(() => caffeinateArguments(0)).toThrow();
    expect(() => caffeinateArguments(123, -1)).toThrow();
    expect(() => caffeinateArguments(123, NaN)).toThrow();
  });
  test('countdown uses wall time, never goes negative after sleep', () => {
    expect(remaining(undefined, 0)).toBe('off');
    expect(remaining({ until: null }, 0)).toBe('until turned off');
    expect(remaining({ until: 61_000 }, 0)).toBe('1:01');
    expect(remaining({ until: 61_000 }, 90_000)).toBe('0:00');
  });
});
