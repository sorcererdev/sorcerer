import * as vscode from 'vscode';
import { ExecuteCommandRequest, type LanguageClient } from 'vscode-languageclient/node';
import { settingOf } from '../shared/settings';
import { placesAction, type TestsForAnswer } from './testPlaces';
import {
  applyNotification, Coalescer, documentText, EMPTY_RESULTS, foldsOf, fromResults, linkOnLine, linksOf, rangesByRole, ROLES, type ResultLine, type ResultsModel,
  type Role, type TestRunNotification,
} from './testView';

// The test run notification the server sends to an editor that lists it in `handles`.
export const TEST_RUN_NOTIFICATION = 'sorcerer/testRun';

// The results document: read-only text the extension supplies, never a file.
const RESULTS = vscode.Uri.parse('spellbook-tests:results');

// How each role is drawn, by theme colour so every theme has its own.
const LOOKS: Record<Role, vscode.DecorationRenderOptions> = {
  passed: { color: new vscode.ThemeColor('testing.iconPassed') },
  failed: { color: new vscode.ThemeColor('testing.iconFailed') },
  broken: { color: new vscode.ThemeColor('editorWarning.foreground') },
  skipped: { color: new vscode.ThemeColor('descriptionForeground') },
  dim: { color: new vscode.ThemeColor('descriptionForeground') },
  output: { color: new vscode.ThemeColor('descriptionForeground') },
  message: { color: new vscode.ThemeColor('testing.iconFailed'), fontWeight: 'bold' },
  name: { fontWeight: 'bold' },
  location: { textDecoration: 'underline' },
  key: { color: new vscode.ThemeColor('textLink.foreground') },
};

// The part of the extension the language client's start hooks into.
export interface TestSupport {
  // listen draws the test run notifications of a language client
  listen(client: LanguageClient): void;
}

// The one test run the server tells the editor to run: the commands send it, the answer is a
// run number (the notifications that follow carry it) or a sentence saying why not.
type RunAnswer = { run: number; title: string } | { stop: string };
type Scope = 'here' | 'file' | 'all' | 'last' | 'failed';

// registerTests makes the test commands (`spellbook.testHere` and the others, see package.json)
// and the results document `spellbook-tests:results`. The server draws a run into it with
// `sorcerer/testRun` notifications (see listen). `clientFor` is the running server of a folder.
export function registerTests(context: vscode.ExtensionContext, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined): TestSupport {
  const results = new ResultsDocument();
  context.subscriptions.push(...results.registrations());
  const tests = new Tests(results, clientFor);
  const command = (id: string, run: () => Promise<void>) => context.subscriptions.push(vscode.commands.registerCommand(id, run));
  command('spellbook.testHere', () => tests.run('here'));
  command('spellbook.testFile', () => tests.run('file'));
  command('spellbook.testAll', () => tests.run('all'));
  command('spellbook.testAgain', () => tests.run('last'));
  command('spellbook.testFailed', () => tests.run('failed'));
  command('spellbook.stopTests', () => tests.stop());
  command('spellbook.goToTests', () => tests.goToTests());
  command('spellbook.showTestResults', () => tests.showResults());
  command('sorcerer.tests.goTo', () => results.goToLine());
  // every listen is a new source: a restarted client starts its run numbers again
  let sources = 0;
  return {
    listen: client => {
      const source = `client-${++sources}`;
      client.onNotification(TEST_RUN_NOTIFICATION, (note: TestRunNotification) => results.apply(note, source));
    },
  };
}

// The results document: its model, the text shown for it and the colours, links and folds
// drawn over it.
class ResultsDocument implements vscode.TextDocumentContentProvider, vscode.DocumentLinkProvider, vscode.FoldingRangeProvider {
  private model: ResultsModel = EMPTY_RESULTS;
  private readonly changed = new vscode.EventEmitter<vscode.Uri>();
  private readonly foldsChanged = new vscode.EventEmitter<void>();
  readonly onDidChange = this.changed.event;
  readonly onDidChangeFoldingRanges = this.foldsChanged.event;
  // appends are drawn at most every 50 ms; started and ended draw at once
  private readonly appends = new Coalescer(() => this.render());
  private readonly looks = new Map<Role, vscode.TextEditorDecorationType>(ROLES.map(role => [role, vscode.window.createTextEditorDecorationType(LOOKS[role])]));

  registrations(): vscode.Disposable[] {
    const selector = { scheme: RESULTS.scheme };
    return [
      vscode.workspace.registerTextDocumentContentProvider(RESULTS.scheme, this),
      vscode.languages.registerDocumentLinkProvider(selector, this),
      vscode.languages.registerFoldingRangeProvider(selector, this),
      vscode.workspace.onDidChangeTextDocument(e => e.document.uri.toString() === RESULTS.toString() && this.paint()),
      vscode.window.onDidChangeVisibleTextEditors(() => this.paint()),
      ...this.looks.values(),
      { dispose: () => this.appends.flush() },
    ];
  }

  hasLines(): boolean {
    return this.model.lines.length > 0;
  }

  // apply draws one notification; one that opens a run also shows the document
  apply(note: TestRunNotification, source: string): void {
    const next = applyNotification(this.model, note, source);
    if (next === this.model) return;
    this.model = next;
    if (note.started === undefined && note.ended === undefined) {
      this.appends.request();
      return;
    }
    this.appends.flush();
    this.render();
    if (note.started !== undefined) void this.open(false);
  }

  // fill draws what `spellbook.testResults` answered, unless a run is already drawn
  fill(answer: { title: string; lines: ResultLine[] }): void {
    this.show(fromResults(this.model, answer));
  }

  private show(model: ResultsModel): void {
    this.model = model;
    this.appends.flush();
    this.render();
  }

  private render(): void {
    this.changed.fire(RESULTS);
    this.foldsChanged.fire();
    this.paint();
  }

  // open shows the document beside the editor, without taking focus unless `focus`
  async open(focus: boolean): Promise<void> {
    const visible = vscode.window.visibleTextEditors.find(e => e.document.uri.toString() === RESULTS.toString());
    if (visible && !focus) return;
    const document = await vscode.workspace.openTextDocument(RESULTS);
    await vscode.window.showTextDocument(document, { viewColumn: visible?.viewColumn ?? vscode.ViewColumn.Beside, preserveFocus: !focus, preview: false });
  }

  visible(): vscode.TextEditor | undefined {
    return vscode.window.visibleTextEditors.find(e => e.document.uri.toString() === RESULTS.toString());
  }

  // goToLine opens the place the cursor's line links to (`⏎` in the results document); a line
  // with no link does nothing
  async goToLine(): Promise<void> {
    const editor = this.visible();
    const link = editor && vscode.window.activeTextEditor === editor && linkOnLine(this.model.lines, editor.selection.active.line);
    if (!link) return;
    const at = new vscode.Position(link.targetLine - 1, 0);
    await vscode.window.showTextDocument(vscode.Uri.parse(link.uri), { selection: new vscode.Range(at, at) });
  }

  provideTextDocumentContent(): string {
    return documentText(this.model.lines);
  }

  provideDocumentLinks(): vscode.DocumentLink[] {
    return linksOf(this.model.lines).map(link => {
      const range = new vscode.Range(link.line, link.start, link.line, link.end);
      return new vscode.DocumentLink(range, vscode.Uri.parse(link.uri).with({ fragment: `L${link.targetLine}` }));
    });
  }

  provideFoldingRanges(): vscode.FoldingRange[] {
    return foldsOf(this.model.lines).map(fold => new vscode.FoldingRange(fold.start, fold.end));
  }

  // paint colours the lines in every editor showing the document; run again on each change,
  // because a change of the text moves what a decoration covered
  private paint(): void {
    const ranges = rangesByRole(this.model.lines);
    for (const editor of vscode.window.visibleTextEditors) {
      if (editor.document.uri.toString() !== RESULTS.toString()) continue;
      for (const role of ROLES) {
        const look = this.looks.get(role);
        if (look) editor.setDecorations(look, ranges[role].map(r => new vscode.Range(r.line, r.start, r.line, r.end)));
      }
    }
  }
}

// The commands' work: ask the server of the folder the editor is in.
class Tests {
  constructor(private readonly results: ResultsDocument, private readonly clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined) {}

  async run(scope: Scope): Promise<void> {
    const found = this.here();
    if (!found) return;
    if (scope === 'here' || scope === 'file') await saveBeforeTest(vscode.window.activeTextEditor);
    const editor = vscode.window.activeTextEditor;
    const argument: Record<string, unknown> = { uri: found.uri.toString(), scope };
    if (scope === 'here' && editor) argument.position = { line: editor.selection.active.line, character: editor.selection.active.character };
    const answer = await this.ask<RunAnswer>(found.client, 'spellbook.test', argument);
    if (answer && 'stop' in answer) void vscode.window.showInformationMessage(answer.stop);
    else if (answer) vscode.window.setStatusBarMessage(answer.title, 6000);
  }

  async stop(): Promise<void> {
    const found = this.here();
    const answer = found && await this.ask<{ stop?: string }>(found.client, 'spellbook.testStop');
    if (answer?.stop) void vscode.window.showInformationMessage(answer.stop);
  }

  // showResults toggles the results document: closed when it is the active editor, focused when
  // it is shown elsewhere, opened otherwise (filled from the last run when nothing is drawn yet)
  async showResults(): Promise<void> {
    if (this.results.visible() && vscode.window.activeTextEditor === this.results.visible()) {
      await vscode.commands.executeCommand('workbench.action.closeActiveEditor');
      return;
    }
    const found = this.here();
    if (!this.results.hasLines() && found) {
      const answer = await this.ask<{ title: string; lines: ResultLine[]; stop?: string }>(found.client, 'spellbook.testResults');
      if (answer?.stop) {
        void vscode.window.showInformationMessage(answer.stop);
        return;
      }
      if (answer) this.results.fill(answer);
    }
    await this.results.open(true);
  }

  async goToTests(): Promise<void> {
    const found = this.here();
    const editor = vscode.window.activeTextEditor;
    if (!found || !editor) return;
    const position = { line: editor.selection.active.line, character: editor.selection.active.character };
    const answer = await this.ask<TestsForAnswer>(found.client, 'spellbook.testsFor', { uri: found.uri.toString(), position, editorPicks: true });
    if (!answer) return;
    const action = placesAction(answer);
    if (action.kind === 'say') void vscode.window.showInformationMessage(action.text);
    else if (action.kind === 'create') await vscode.window.showTextDocument(await vscode.workspace.openTextDocument(vscode.Uri.parse(action.uri).with({ scheme: 'untitled' })));
    else if (action.kind === 'pick') {
      const picked = await vscode.window.showQuickPick(action.places.map(place => ({ label: place.label, place })), { placeHolder: 'Which one?' });
      if (!picked) return;
      const at = new vscode.Position(picked.place.line, 0);
      await vscode.window.showTextDocument(vscode.Uri.parse(picked.place.uri), { selection: new vscode.Range(at, at) });
    }
  }

  // here is the file of the active editor and the server of its folder, or, with no editor, the
  // first folder with a server; undefined (and a message) when none runs
  private here(): { uri: vscode.Uri; client: LanguageClient } | undefined {
    const uri = vscode.window.activeTextEditor?.document.uri;
    const folder = (uri && vscode.workspace.getWorkspaceFolder(uri)) ?? vscode.workspace.workspaceFolders?.find(f => this.clientFor(f));
    const client = folder && this.clientFor(folder);
    if (!folder || !client) {
      void vscode.window.showWarningMessage('spellbook: no server is running for this file');
      return undefined;
    }
    return { uri: uri && uri.scheme === 'file' ? uri : folder.uri, client };
  }

  private async ask<T>(client: LanguageClient, command: string, ...args: unknown[]): Promise<T | undefined> {
    try {
      return (await client.sendRequest(ExecuteCommandRequest.type, { command, arguments: args })) as T;
    } catch (err) {
      void vscode.window.showErrorMessage(`spellbook: ${command} failed: ${err instanceof Error ? err.message : String(err)}`);
      return undefined;
    }
  }
}

// saveBeforeTest saves the editor's file when the `sorcerer.spellbook.saveBeforeTest` setting (on)
// says so and it has unsaved changes: the run reads the file from disk.
async function saveBeforeTest(editor: vscode.TextEditor | undefined): Promise<void> {
  const wanted = settingOf<boolean>(vscode.workspace.getConfiguration(), 'spellbook', 'saveBeforeTest') ?? true;
  if (wanted && editor?.document.isDirty && editor.document.uri.scheme === 'file') await editor.document.save();
}
