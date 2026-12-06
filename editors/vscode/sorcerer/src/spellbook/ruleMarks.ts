import * as vscode from 'vscode';
import { type RuleSeverity, ruleLooks } from './marks';

const SEVERITIES: readonly RuleSeverity[] = ['error', 'warning', 'info'];

// registerRuleMarks draws a `≡` in the gutter of every line with a rule finding, in the colour
// of its severity, apart from the Problems panel's own look; it redraws when diagnostics change
// or an editor comes into view. A gutter icon is an image and takes no theme colour, so each
// severity has a light and a dark SVG (media/rule-*.svg).
export function registerRuleMarks(context: vscode.ExtensionContext): void {
  const decorations = new Map(SEVERITIES.map(severity => [severity, decorationFor(context, severity)]));
  const redraw = () => vscode.window.visibleTextEditors
    .filter(editor => editor.document.uri.scheme === 'file')
    .forEach(editor => drawOn(editor, decorations));
  context.subscriptions.push(
    ...decorations.values(),
    vscode.languages.onDidChangeDiagnostics(redraw),
    vscode.window.onDidChangeVisibleTextEditors(redraw),
  );
  redraw();
}

function decorationFor(context: vscode.ExtensionContext, severity: RuleSeverity): vscode.TextEditorDecorationType {
  const icon = (theme: 'light' | 'dark') => vscode.Uri.joinPath(context.extensionUri, 'media', `rule-${severity}-${theme}.svg`);
  return vscode.window.createTextEditorDecorationType({
    gutterIconSize: 'contain',
    light: { gutterIconPath: icon('light') },
    dark: { gutterIconPath: icon('dark') },
  });
}

function drawOn(editor: vscode.TextEditor, decorations: Map<RuleSeverity, vscode.TextEditorDecorationType>): void {
  const looks = ruleLooks(vscode.languages.getDiagnostics(editor.document.uri)
    .map(d => ({ source: d.source, code: d.code, severity: d.severity, range: d.range })));
  for (const severity of SEVERITIES) {
    const ranges = looks.filter(look => look.severity === severity).map(look => new vscode.Range(look.line, 0, look.line, 0));
    editor.setDecorations(decorations.get(severity)!, ranges);
  }
}
