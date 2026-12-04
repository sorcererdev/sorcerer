import * as vscode from 'vscode';
import { forDocument, statusText, type WorkingUnit } from './working';

// Working draws the units a server is working on as grey text at the end of each one's first
// line, in the editors showing them, and takes it away when the server says it is done. VS Code
// moves a decoration with the text as the person types, so the text stays on its line; it is
// drawn again when an editor opens or comes back into view. While anything is worked on, the
// status bar says so with a spinning icon (`$(sync~spin) lackey: researching…`): VS Code
// spins it itself, at no cost here. The grey text does not spin: redrawing every editor's
// decorations ten times a second to cycle a glyph costs more than it shows (decided 2026-11-27).
// A product can put a sentence of its own in the status bar in place of the units' (`say`:
// lackey's running task, with a clock it ticks).
export class Working implements vscode.Disposable {
  private units: WorkingUnit[] = [];
  private said: StatusSaid | undefined;
  private statusText: string | undefined;
  private readonly everShown: WorkingUnit[] = [];
  private readonly type = vscode.window.createTextEditorDecorationType({});
  private readonly redraw = vscode.window.onDidChangeVisibleTextEditors(() => this.draw());
  private readonly status = vscode.window.createStatusBarItem(vscode.StatusBarAlignment.Left, 50);

  // show replaces what is drawn with these units; none clears it.
  show(units: WorkingUnit[]): void {
    this.units = units;
    this.everShown.push(...units);
    this.draw();
    this.showStatus();
  }

  // say puts this in the status bar in place of the units' text; undefined gives it back.
  say(said: StatusSaid | undefined): void {
    this.said = said;
    this.showStatus();
  }

  clear(): void {
    this.said = undefined;
    this.show([]);
  }

  // statusShown is the status bar's text now, undefined while it is hidden, for the end-to-end
  // tests (they look at it while the work runs: a history would grow with every clock tick).
  statusShown(): string | undefined {
    return this.statusText;
  }

  // drawn is what is drawn now, for the end-to-end tests.
  drawn(): WorkingUnit[] {
    return this.units;
  }

  // everDrawn is every unit drawn since the start, for the end-to-end tests: a fast server
  // draws and clears between two looks.
  everDrawn(): WorkingUnit[] {
    return this.everShown;
  }

  dispose(): void {
    this.redraw.dispose();
    this.type.dispose();
    this.status.dispose();
  }

  private showStatus(): void {
    const text = this.said?.text ?? statusText(this.units);
    this.statusText = text;
    if (text === undefined) {
      this.status.hide();
      return;
    }
    this.status.text = text;
    this.status.command = this.said?.command;
    this.status.backgroundColor = this.said?.warning ? new vscode.ThemeColor('statusBarItem.warningBackground') : undefined;
    this.status.show();
  }

  private draw(): void {
    for (const editor of vscode.window.visibleTextEditors) {
      editor.setDecorations(this.type, forDocument(this.units, editor.document.uri.toString()).flatMap(unit => decoration(editor, unit)));
    }
  }
}

// What a product says in the status bar in place of the units' text: the text, what a click
// runs, and whether it wants the warning colour.
export interface StatusSaid {
  text: string;
  command?: vscode.Command;
  warning?: boolean;
}

// decoration is the text after the unit's first line, none when the document has no such line.
function decoration(editor: vscode.TextEditor, unit: WorkingUnit): vscode.DecorationOptions[] {
  if (unit.line >= editor.document.lineCount) return [];
  const end = editor.document.lineAt(unit.line).range.end;
  return [{
    range: new vscode.Range(end, end),
    renderOptions: {
      after: { contentText: unit.text, color: new vscode.ThemeColor('editorCodeLens.foreground'), margin: '0 0 0 2em', fontStyle: 'italic' },
    },
  }];
}
