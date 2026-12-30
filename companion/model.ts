export function startsExpanded(argv: string[]): boolean {
  return argv.includes('--expanded');
}

export type Awake = { until: number | null } | undefined;
export function remaining(awake: Awake, now: number): string {
  if (!awake) return 'off';
  if (awake.until === null) return 'until turned off';
  const seconds = Math.max(0, Math.ceil((awake.until - now) / 1000));
  return `${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, '0')}`;
}

export function caffeinateArguments(pid: number, minutes?: number): string[] {
  if (!Number.isSafeInteger(pid) || pid <= 1) throw new Error('Invalid owner process');
  if (minutes !== undefined && (!Number.isFinite(minutes) || minutes <= 0)) {
    throw new Error('Invalid duration');
  }
  return ['-di', '-w', String(pid), ...(minutes === undefined ? [] : ['-t', String(Math.ceil(minutes * 60))])];
}
