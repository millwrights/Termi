import { pointerDisplay } from './display';
import { createHistory } from './history';

declare const ObjC: any;
declare const $: any;

// One line for a shell command, over any app. Termi runs it.
export function createCommandBar(writeAction: (action: object) => void) {
  const width = 640, height = 56;
  const history = createHistory();
  let focused = false;
  const white = (alpha: number) => $.NSColor.colorWithCalibratedWhiteAlpha(1, alpha);
  const mono = (size: number) => $.NSFont.monospacedSystemFontOfSizeWeight(size, $.NSFontWeightRegular);

  ObjC.registerSubclass({ name: 'TermiCommandPanel', superclass: 'NSPanel', methods: {
    canBecomeKeyWindow: { types: ['bool', []], implementation() { return true; } },
  } });
  const panel = $.TermiCommandPanel.alloc.initWithContentRectStyleMaskBackingDefer(
    $.NSMakeRect(0, 0, width, height), $.NSWindowStyleMaskBorderless | $.NSWindowStyleMaskNonactivatingPanel,
    $.NSBackingStoreBuffered, false);
  panel.title = 'Termi command';
  panel.backgroundColor = $.NSColor.clearColor;
  panel.opaque = false;
  panel.hasShadow = true;
  panel.level = $.NSStatusWindowLevel;
  panel.hidesOnDeactivate = false;
  panel.collectionBehavior = $.NSWindowCollectionBehaviorCanJoinAllSpaces | $.NSWindowCollectionBehaviorFullScreenAuxiliary;

  ObjC.registerSubclass({ name: 'TermiCommandSurface', superclass: 'NSView', methods: {
    'drawRect:': { implementation(this: any) {
      const path = $.NSBezierPath.bezierPathWithRoundedRectXRadiusYRadius($.NSInsetRect(this.bounds, 0.5, 0.5), 14, 14);
      $.NSColor.colorWithCalibratedWhiteAlpha(0.07, 0.97).setFill;
      path.fill;
      white($.NSWorkspace.sharedWorkspace.accessibilityDisplayShouldIncreaseContrast ? 0.8 : 0.22).setStroke;
      path.stroke;
    } },
  } });
  const surface = $.TermiCommandSurface.alloc.initWithFrame($.NSMakeRect(0, 0, width, height));
  panel.contentView = surface;
  const prompt = $.NSTextField.labelWithString('❯');
  prompt.font = mono(18);
  prompt.textColor = $.NSColor.colorWithCalibratedRedGreenBlueAlpha(0.44, 0.86, 0.65, 1);
  prompt.frame = $.NSMakeRect(18, 16, 20, 24);
  surface.addSubview(prompt);
  const field = $.NSTextField.alloc.initWithFrame($.NSMakeRect(42, 16, width - 60, 24));
  field.font = mono(18);
  field.textColor = white(0.95);
  field.appearance = $.NSAppearance.appearanceNamed($.NSAppearanceNameDarkAqua);
  field.bordered = false;
  field.bezeled = false;
  field.drawsBackground = false;
  field.focusRingType = $.NSFocusRingTypeNone;
  field.usesSingleLineMode = true;
  field.cell.scrollable = true;
  field.placeholderString = 'run a shell command';
  field.setAccessibilityLabel('Shell command');
  surface.addSubview(field);

  const text = () => String(ObjC.unwrap(field.stringValue) ?? '');
  const put = (value: string) => {
    field.stringValue = value;
    const editor = field.currentEditor;
    if (editor && !editor.isNil()) editor.selectedRange = $.NSMakeRange(Number($(value).length), 0);
  };
  const close = () => { focused = false; panel.orderOut(null); };
  const show = () => {
    const area = pointerDisplay().visibleFrame;
    panel.setFrameOrigin($.NSMakePoint(Number(area.origin.x) + (Number(area.size.width) - width) / 2,
      Number(area.origin.y) + Number(area.size.height) * 0.7));
    history.reset();
    field.stringValue = '';
    panel.makeKeyAndOrderFront(null);
    panel.makeFirstResponder(field);
    // Typographic replacements would change the command.
    const editor = panel.fieldEditorForObject(true, field);
    editor.automaticQuoteSubstitutionEnabled = false;
    editor.automaticDashSubstitutionEnabled = false;
    editor.automaticTextReplacementEnabled = false;
    editor.automaticSpellingCorrectionEnabled = false;
  };
  const submit = () => {
    const command = text().trim();
    if (command) {
      try { writeAction({ kind: 'run', command }); }
      catch (error) { console.log('termi command: ' + String(error)); return; }
      history.add(command);
    }
    close();
  };
  const isVisible = () => Boolean(panel.isVisible);
  return {
    toggle() { if (isVisible()) close(); else show(); },
    close,
    isVisible,
    // Clicking elsewhere closes it.
    tick() {
      if (!isVisible()) return;
      const key = Boolean(panel.isKeyWindow);
      if (focused && !key) close(); else focused = key;
    },
    handleEvent(event: any): boolean {
      const window = Number(event.windowNumber);
      if (!isVisible() || (window !== Number(panel.windowNumber) && !(window === 0 && panel.isKeyWindow))
        || Number(event.type) !== Number($.NSEventTypeKeyDown)) return false;
      const editor = field.currentEditor;
      // Return and arrows belong to an input method while it composes.
      if (editor && !editor.isNil() && editor.hasMarkedText) return false;
      const key = Number(event.keyCode);
      const modifiers = Number(event.modifierFlags) & (Number($.NSEventModifierFlagCommand) | Number($.NSEventModifierFlagShift)
        | Number($.NSEventModifierFlagControl) | Number($.NSEventModifierFlagOption));
      if (key === 53) { close(); return true; }
      if (modifiers === 0 && [36, 76].includes(key)) { submit(); return true; }
      if (modifiers === 0 && [125, 126].includes(key)) { put(history.move(key === 126 ? -1 : 1, text())); return true; }
      if (modifiers !== Number($.NSEventModifierFlagCommand)) return false;
      // This process has no Edit menu to carry these.
      const char = ObjC.unwrap(event.charactersIgnoringModifiers);
      if (char === 'w') close();
      else if (!editor || editor.isNil()) return false;
      else if (char === 'v') editor.pasteAsPlainText(null);
      else if (char === 'c') editor.copy(null);
      else if (char === 'x') editor.cut(null);
      else if (char === 'a') editor.selectAll(null);
      else return false;
      return true;
    },
    smokeType(value: string) { put(value); },
    smokeText: text,
    snapshot(path: string) {
      const bitmap = surface.bitmapImageRepForCachingDisplayInRect(surface.bounds);
      surface.cacheDisplayInRectToBitmapImageRep(surface.bounds, bitmap);
      bitmap.representationUsingTypeProperties($.NSBitmapImageFileTypePNG, $.NSDictionary.dictionary).writeToFileAtomically(path, true);
    },
  };
}
