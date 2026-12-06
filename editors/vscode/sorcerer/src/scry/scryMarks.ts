import * as vscode from 'vscode';
import { newSettingOf } from '../shared/settings';
import { type IssueType, type LineLook, looksOf } from './looks';

// Where the words after a line stop: the first sentence is cut to this many characters. A rule
// of the display (the Neovim plugin's `bug_text_width`), not a limit on what scry says.
const TEXT_WIDTH = 60;

// The colour of the words after a line, by kind: the theme's own, so every theme has its own.
const TEXT_COLORS: Record<IssueType | 'stale', string> = {
  bug: 'editorError.foreground',
  assumption: 'editorWarning.foreground',
  design: 'editorWarning.foreground',
  convention: 'editorInfo.foreground',
  other: 'descriptionForeground',
  stale: 'descriptionForeground',
};

// What one editor shows: its document and the looks drawn on it.
export interface DrawnLooks {
  uri: string;
  looks: LineLook[];
}

// What the drawing is switched by: `sorcerer.scry.signs` and `sorcerer.scry.text`.
interface Switches {
  signs: boolean;
  text: boolean;
}

// The part of the extension the end-to-end tests read.
export interface ScryMarks {
  // drawn is the looks of every visible editor, as drawn last
  drawn(): DrawnLooks[];
}

// registerScryMarks draws scry's findings in the visible editors, apart from the Problems
// panel's own look:
// 1. a gutter icon on each line with a finding, by its kind (`signs`);
// 2. the finding's first sentence after the line, in the theme's colour for its kind, dimmed to
//    70% (`text`).
// A gutter icon is an image and takes no theme colour, so each kind has a light and a dark SVG
// (media/scry-*.svg); the words do use the theme's colours. It redraws when diagnostics or the
// two settings change, or an editor comes into view.
export function registerScryMarks(context: vscode.ExtensionContext): ScryMarks {
  const types: Decorations = {
    withIcons: new Map(KINDS.map(kind => [kind, decorationFor(context, kind, true)])),
    withoutIcons: new Map(KINDS.map(kind => [kind, decorationFor(context, kind, false)])),
  };
  const drawn = new Map<string, DrawnLooks>();
  const redraw = () => {
    drawn.clear();
    for (const editor of vscode.window.visibleTextEditors.filter(editor => editor.document.uri.scheme === 'file')) {
      const shown = drawOn(editor, types, switches());
      if (shown.looks.length > 0) drawn.set(shown.uri, shown);
    }
  };
  context.subscriptions.push(
    ...types.withIcons.values(),
    ...types.withoutIcons.values(),
    vscode.languages.onDidChangeDiagnostics(redraw),
    vscode.window.onDidChangeVisibleTextEditors(redraw),
    vscode.workspace.onDidChangeConfiguration(e => e.affectsConfiguration('sorcerer.scry') && redraw()),
  );
  redraw();
  return { drawn: () => [...drawn.values()] };
}

const KINDS: readonly (IssueType | 'stale')[] = ['bug', 'assumption', 'convention', 'design', 'other', 'stale'];

function switches(): Switches {
  const settings = vscode.workspace.getConfiguration();
  return { signs: newSettingOf<boolean>(settings, 'scry', 'signs') ?? true, text: newSettingOf<boolean>(settings, 'scry', 'text') ?? true };
}

// The decoration types of each kind, with their gutter icons and without: a type's icon cannot
// be taken away, so the `signs` setting picks which set draws.
interface Decorations {
  withIcons: Map<IssueType | 'stale', vscode.TextEditorDecorationType>;
  withoutIcons: Map<IssueType | 'stale', vscode.TextEditorDecorationType>;
}

// decorationFor is the look of one kind: its two gutter icons (when `icons`) and the colour of
// its words. A stale finding is one look for every kind, dimmed throughout.
//
// VS Code has no opacity for `after` text; the value is appended to `text-decoration`, the usual
// way round it, so the words are dimmed by CSS VS Code passes through. If a VS Code release stops
// that, the words lose only the dimming.
function decorationFor(context: vscode.ExtensionContext, kind: IssueType | 'stale', icons: boolean): vscode.TextEditorDecorationType {
  const icon = (theme: 'light' | 'dark') => vscode.Uri.joinPath(context.extensionUri, 'media', `scry-${kind}-${theme}.svg`);
  return vscode.window.createTextEditorDecorationType({
    isWholeLine: true,
    ...(icons ? { gutterIconSize: 'contain', light: { gutterIconPath: icon('light') }, dark: { gutterIconPath: icon('dark') } } : {}),
    after: { color: new vscode.ThemeColor(TEXT_COLORS[kind]), margin: '0 0 0 2em', textDecoration: 'none; opacity: 0.7' },
  });
}

// drawOn draws the editor's document's looks and gives them
function drawOn(editor: vscode.TextEditor, types: Decorations, on: Switches): DrawnLooks {
  const diagnostics = vscode.languages.getDiagnostics(editor.document.uri)
    .map(d => ({ source: d.source, code: typeof d.code === 'object' ? String(d.code.value) : String(d.code ?? ''), message: d.message, line: d.range.start.line }));
  const looks = looksOf(diagnostics, TEXT_WIDTH).filter(look => look.line < editor.document.lineCount);
  const [used, unused] = on.signs ? [types.withIcons, types.withoutIcons] : [types.withoutIcons, types.withIcons];
  for (const kind of KINDS) {
    const ofKind = looks.filter(look => (look.stale ? 'stale' : look.type) === kind);
    editor.setDecorations(used.get(kind)!, ofKind.map(look => decorated(editor, look, on)));
    editor.setDecorations(unused.get(kind)!, []);
  }
  return { uri: editor.document.uri.toString(), looks };
}

function decorated(editor: vscode.TextEditor, look: LineLook, on: Switches): vscode.DecorationOptions {
  const end = editor.document.lineAt(look.line).range.end;
  return {
    range: new vscode.Range(end, end),
    renderOptions: on.text ? { after: { contentText: look.text } } : undefined,
  };
}
