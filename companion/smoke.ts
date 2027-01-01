import { copyFile, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { resolve, join } from 'node:path';

if (process.platform !== 'darwin') throw new Error('Native smoke test requires macOS');
const directory = await mkdtemp(join(tmpdir(), 'termi-companion-smoke-'));
try {
  await writeFile(join(directory, 'sessions'), JSON.stringify({ updated: Date.now(), sessions: [{
    id: '7', token: '12', agent: 'codex', label: 'API migration', cwd: '/work/api',
    state: 'waiting', done: false, screen: 'Would you like to run the following command?\n\n  $ bun test\n\n› 1. Yes, proceed (y)\n  2. Yes, and do not ask again (p)\n  3. No, and tell Codex what to do differently (esc)',
  }] }));
  const commands = (agents: number, awake: number, anywhere = 0, run = 0) => writeFile(join(directory, 'commands'), JSON.stringify({ agents, anywhere, run, awake,
    keys: { agents: [{ chars: ['j', 'J'], mods: 1 << 20 }], awake: [{ chars: ['k', 'K'], mods: (1 << 20) | (1 << 17) }] } }));
  await commands(0, 0);
  const permissions = Bun.spawn(['/usr/bin/osascript', '-l', 'JavaScript',
    resolve('companion/generated/companion.js'), directory, String(process.pid), '--preview', '--snapshot', '--self-test-sessions'],
  { stdout: 'inherit', stderr: 'inherit' });
  const permissionsTimeout = setTimeout(() => permissions.kill(), 15_000);
  const permissionsCode = await permissions.exited;
  clearTimeout(permissionsTimeout);
  if (permissionsCode !== 0) throw new Error(`Session board smoke test exited ${permissionsCode}`);
  console.log(await readFile(join(directory, 'sessions-smoke-test'), 'utf8'));
  const response = JSON.parse(await readFile(join(directory, 'action'), 'utf8'));
  if (response.kind !== 'respond' || response.id !== '7' || response.token !== '12' || response.keys !== '\r') {
    throw new Error('Keyboard response targeted the wrong pane or choice');
  }
  await copyFile(join(directory, 'board.png'), '/private/tmp/termi-session-board.png');
  await copyFile(join(directory, 'board-pressed.png'), '/private/tmp/termi-session-board-pressed.png');
  await copyFile(join(directory, 'panel.png'), '/private/tmp/termi-session-notch.png');
  await copyFile(join(directory, 'bar.png'), '/private/tmp/termi-command-bar.png');
  const companionState = JSON.parse(await readFile(join(directory, 'state.json'), 'utf8'));
  if (companionState.waiting !== 1) throw new Error('Compact companion lost its waiting indicator');
  await rm(join(directory, 'sessions'));
  const exportAvatar = Bun.spawn(['cargo', 'test', '--locked', 'companion_uses_the_tab_mascot_and_its_live_animation_phase'], {
    env: { ...process.env, TERMI_AVATAR_FIXTURE: join(directory, 'avatar') }, stdout: 'inherit', stderr: 'inherit',
  });
  if (await exportAvatar.exited !== 0) throw new Error('Tab avatar export failed');
  await rm(join(directory, 'action'));
  await writeFile(join(directory, 'tasks'), 'active 2\n1 working\n2 idle\n');
  const child = Bun.spawn(['/usr/bin/osascript', '-l', 'JavaScript',
    resolve('companion/generated/companion.js'), directory, String(process.pid),
    '--preview', '--expanded', '--self-test', '--test-agent', '--task-age=3661'],
  { stdout: 'inherit', stderr: 'inherit' });
  const timeout = setTimeout(() => child.kill(), 15_000);
  const code = await child.exited;
  clearTimeout(timeout);
  if (code !== 0) throw new Error(`Native smoke test exited ${code}`);
  console.log(await readFile(join(directory, 'smoke-test'), 'utf8'));
  const focus = JSON.parse(await readFile(join(directory, 'action'), 'utf8'));
  if (focus.kind !== 'focus' || focus.id !== '1') throw new Error('Mascot click missed the running tab');
  // Shortcuts from Termi: one press opens or starts, the next closes or stops.
  // The agents window must open alone, with the companion compact or off.
  type Seen = { board: boolean; bar: boolean; companion: boolean; expanded: boolean; awake: boolean };
  const shortcuts = async (flags: string[], steps: [agents: number, awake: number, seen: Seen, anywhere?: number, run?: number][]) => {
    await commands(0, 0);
    await rm(join(directory, 'state.json'), { force: true });
    const child = Bun.spawn(['/usr/bin/osascript', '-l', 'JavaScript',
      resolve('companion/generated/companion.js'), directory, String(process.pid), '--preview', '--snapshot', ...flags],
    { stdout: 'inherit', stderr: 'inherit' });
    try {
      for (const [agents, awake, seen, anywhere, run] of steps) {
        await commands(agents, awake, anywhere, run);
        let last = '';
        const deadline = Date.now() + 8000;
        while (last !== JSON.stringify(seen)) {
          if (Date.now() > deadline) throw new Error(`Shortcuts ${flags} ${agents},${awake}: ${last}, expected ${JSON.stringify(seen)}`);
          await Bun.sleep(100);
          const state = JSON.parse(await readFile(join(directory, 'state.json'), 'utf8').catch(() => 'null'));
          if (state) last = JSON.stringify({ board: state.boardVisible, bar: state.barVisible, companion: state.companionVisible,
            expanded: state.expanded, awake: Boolean(state.awake) && state.awakeRunning });
        }
        if (awake % 2) await copyFile(join(directory, 'panel.png'), '/private/tmp/termi-companion-awake.png');
      }
    } finally { child.kill(); await child.exited; }
  };
  const compact = { board: false, bar: false, companion: true, expanded: false, awake: false };
  const off = { board: false, bar: false, companion: false, expanded: false, awake: false };
  await shortcuts([], [[0, 0, compact], [1, 0, { ...compact, board: true }], [2, 0, compact],
    [2, 1, { ...compact, expanded: true, awake: true }], [2, 2, { ...compact, expanded: true }]]);
  await shortcuts(['--agents-only'], [[0, 0, off], [1, 0, { ...off, board: true }], [2, 0, off],
    [2, 0, { ...off, board: true }, 1], [2, 0, off, 2],
    [2, 0, { ...off, bar: true }, 2, 1], [2, 0, off, 2, 2]]);
  console.log('shortcuts: agents window opens alone, keep awake toggles on and off');
} finally {
  await rm(directory, { recursive: true, force: true });
}
