import { expect, test } from 'bun:test';
import { createHistory } from './history';

test('walks back and returns to the unfinished text', () => {
  const history = createHistory();
  expect(history.move(-1, 'dra')).toBe('dra');
  history.add('one');
  history.add('two');
  expect(history.move(-1, 'dra')).toBe('two');
  expect(history.move(-1, 'two')).toBe('one');
  expect(history.move(-1, 'one')).toBe('one');
  expect(history.move(1, 'one')).toBe('two');
  expect(history.move(1, 'two')).toBe('dra');
  expect(history.move(1, 'dra')).toBe('dra');
});

test('keeps one copy of a command, up to the limit', () => {
  const history = createHistory(2);
  for (const command of ['a', 'b', 'a', 'c']) history.add(command);
  expect(history.move(-1, '')).toBe('c');
  expect(history.move(-1, '')).toBe('a');
  expect(history.move(-1, '')).toBe('a');
  history.reset();
  expect(history.move(-1, '')).toBe('c');
});
