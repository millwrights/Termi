declare const $: any;

// The display with the pointer, where the user is looking.
export function pointerDisplay(): any {
  const pointer = $.NSEvent.mouseLocation, displays = $.NSScreen.screens;
  for (let i = 0; i < Number(displays.count); i++) {
    const candidate = displays.objectAtIndex(i);
    if ($.NSMouseInRect(pointer, candidate.frame, false)) return candidate;
  }
  return $.NSScreen.mainScreen;
}
