import { relative, sep } from 'node:path';
import * as vscode from 'vscode';
import type { LanguageClient } from 'vscode-languageclient/node';
import { answerOfNewest, Latest } from '../shared/latest';
import { type AskedBy, saysNoServer } from './statusAsks';
import type { Shared } from '../shared/shared';
import { enterRow, newRoot, runCheckOf, switchRoot } from './statusActions';
import { type StatusIcon, type StatusNode, type StatusReply, statusHeading, statusTree, stepKey } from './statusTree';
import { type Asker, type Server } from './newFlow';
import { type Askers, generateIn, serverOf } from './newCommand';
import type { ApplyReply, Given } from './newFlow';
import type { GenerateWindow } from './generatePanel';

const VIEW = 'sorcerer.spellbookStatus';
const DEFAULT_TITLE = 'Spellbook status';

// how long a save waits for more saves before the status asks again
const SAVE_WAIT_MS = 300;

// What `spellbook.status` is asked: the root by name and the file the person is in (a path from
// the project's root with `/`), each or neither.
export type StatusRequest = [root: string | null, file: string | null];

// What the end-to-end tests read: the rows drawn now, how many asks were sent so far, and a
// promise that ends once no ask is out and none is waiting for a save's quiet.
export interface StatusTestApi {
  rows(): StatusNode[];
  asksSent(): number;
  ready(): Promise<void>;
}

// The status of one folder's project as the view shows it now.
export interface Shown {
  folder: vscode.WorkspaceFolder;
  reply: StatusReply;
}

// registerStatusView makes the view `sorcerer.spellbookStatus` and its commands (`ctrl+m m` shows
// it; in the view, the tree's own Enter opens the focused row through the row's command, `r`
// checks the selected row, `s` switches the root, `n` starts a new root, `Shift+R` asks again). It returns the pane (the New flow tells it when it wrote files) and the hook the
// end-to-end tests read.
export function registerStatusView(context: vscode.ExtensionContext, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined,
  askers: Askers, shared: Shared, clientStarted: vscode.Event<vscode.WorkspaceFolder>, window: GenerateWindow): { pane: StatusPane; test: StatusTestApi } {
  const pane = new StatusPane(clientFor, askers, shared, window);
  context.subscriptions.push(clientStarted(() => pane.serverStarted()));
  const command = (name: string, run: (node?: StatusNode) => unknown) =>
    context.subscriptions.push(vscode.commands.registerCommand(`sorcerer.status.${name}`, run));
  command('show', () => pane.showHere());
  command('enter', node => enterRow(pane, node ?? pane.selected()));
  command('check', node => runCheckOf(pane, node ?? pane.selected()));
  command('switchRoot', () => switchRoot(pane));
  command('newRoot', () => newRoot(pane));
  command('refresh', () => pane.refreshNow('person'));
  context.subscriptions.push(pane);
  return { pane, test: { rows: () => pane.drawn(), asksSent: () => pane.asksSent(), ready: () => pane.ready() } };
}

// The status view: the tree of the last status the server sent, redrawn on each answer.
//
// When it asks again (every ask is a ticket, and only the newest answer is drawn):
// 1. 300 ms after a file of the folder is saved, once the view is on screen;
// 2. when the view comes on screen, after an apply, after a check answers, and on `R`;
// each ask names the root the view stays on, so a save in another file does not change it.
export class StatusPane implements vscode.TreeDataProvider<StatusNode>, vscode.Disposable {
  private current: Shown | undefined;
  private rows: StatusNode[] = [];
  private readonly checking = new Set<string>();
  private readonly outputs = new Map<string, string[]>();
  private readonly tickets = new Latest();
  private out = 0;
  private sentCount = 0;
  private saveTimer: ReturnType<typeof setTimeout> | undefined;
  private readonly changed = new vscode.EventEmitter<StatusNode | undefined>();
  readonly onDidChangeTreeData = this.changed.event;
  private readonly view = vscode.window.createTreeView<StatusNode>(VIEW, { treeDataProvider: this, showCollapseAll: true });
  private readonly listeners: vscode.Disposable[] = [];

  constructor(private readonly clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined, private readonly askers: Askers, readonly shared: Shared,
    private readonly window: GenerateWindow) {
    this.listeners.push(
      this.view,
      this.view.onDidChangeVisibility(e => e.visible && void this.refreshNow('view')),
      vscode.workspace.onDidSaveTextDocument(doc => this.saved(doc)),
    );
  }

  dispose(): void {
    clearTimeout(this.saveTimer);
    for (const listener of this.listeners) listener.dispose();
  }

  // how many `spellbook.status` asks were sent, for the tests
  asksSent(): number {
    return this.sentCount;
  }

  // what is drawn, for the tests
  drawn(): StatusNode[] {
    return this.rows;
  }

  // the status shown now, or undefined before the first answer
  shown(): Shown | undefined {
    return this.current;
  }

  // the row the person is on, if any
  selected(): StatusNode | undefined {
    return this.view.selection[0];
  }

  askerFor(folder: vscode.WorkspaceFolder): Asker {
    return this.askers.for(folder);
  }

  // generate runs a generator in the folder, in the generator window when it can (generateIn).
  generate(folder: vscode.WorkspaceFolder, given: Given): Promise<ApplyReply | undefined> {
    return generateIn(this.clientFor, folder, this.askerFor(folder), this.window, given);
  }

  // serverOf is the folder's spellbook server, or undefined (and said) when none runs there.
  serverOf(folder: vscode.WorkspaceFolder, by: AskedBy = 'person'): Server | undefined {
    const client = this.clientFor(folder);
    if (!client && saysNoServer(by)) void vscode.window.showWarningMessage(notRunningText(folder));
    return client && serverOf(client);
  }

  // ready ends once no ask is out and no save is waiting to ask.
  async ready(): Promise<void> {
    while (this.out > 0 || this.saveTimer) await new Promise(resolve => setTimeout(resolve, 20));
  }

  // showHere reveals the view and shows the root of the file in hand (else the one shown).
  async showHere(): Promise<void> {
    const folder = await folderOfEditor() ?? this.current?.folder;
    if (!folder) return void vscode.window.showWarningMessage('spellbook status: open a file of a project first');
    await vscode.commands.executeCommand(`${VIEW}.focus`);
    await this.ask(folder, [null, fileInHand(folder)]);
  }

  // showRoot reveals the view and shows this root.
  async showRoot(folder: vscode.WorkspaceFolder, root: string): Promise<void> {
    await vscode.commands.executeCommand(`${VIEW}.focus`);
    await this.ask(folder, [root, null]);
  }

  // refreshNow asks for the root shown again, or for the file in hand's when none is shown yet.
  async refreshNow(by: AskedBy = 'person'): Promise<void> {
    const now = this.current;
    if (now) await this.ask(now.folder, [now.reply.root, null], by);
    else await this.showHereQuietly(by);
  }

  // serverStarted asks once a folder's server is up, when the view is on screen with nothing
  // drawn yet (it came on screen before the server started).
  serverStarted(): void {
    if (this.view.visible && !this.current) void this.refreshNow('view');
  }

  // ask sends `spellbook.status` and draws the answer unless a later ask overtook it; a stop
  // (the sentence the server ends with) is said as a warning. It gives the reply drawn: its own,
  // or when a later ask overtook it, the one that ask draws. Only a failure or a stop gives
  // undefined.
  async ask(folder: vscode.WorkspaceFolder, request: StatusRequest, by: AskedBy = 'person'): Promise<StatusReply | undefined> {
    const server = this.serverOf(folder, by);
    if (!server) return undefined;
    const ticket = this.tickets.ask();
    const answer = await this.sent(server, request);
    if (answer === undefined) return undefined;
    return answerOfNewest(this.tickets, ticket, () => this.taken(folder, answer.reply), () => this.drawnByNewer());
  }

  // sent runs the ask and counts it as out until it answers; a failure is said.
  private async sent(server: Server, request: StatusRequest): Promise<{ reply: unknown } | undefined> {
    this.out += 1;
    this.sentCount += 1;
    try {
      return { reply: await server.run('spellbook.status', request) };
    } catch (err) {
      void vscode.window.showWarningMessage(failedText(err));
      return undefined;
    } finally {
      this.out -= 1;
    }
  }

  // runChecks runs the checks of these steps (numbers) of a sequence of `root` (the root shown, by
  // default) one after the other: after each, the status is asked and drawn, and a check that did
  // not pass ends the run. A refusal (the project is not trusted) or a problem is the server's
  // sentence, said as a warning.
  async runChecks(folder: vscode.WorkspaceFolder, sequence: string, numbers: number[], root: string | null = this.current?.reply.root ?? null): Promise<void> {
    const [number, ...rest] = numbers;
    if (number === undefined || this.checking.size > 0) return;
    const key = stepKey(root, sequence, number);
    this.startChecking(key);
    const answer = await this.checkAnswer(folder, [sequence, root, number]);
    this.checking.delete(key);
    this.keepOutput(key, answer);
    const reply = await this.ask(folder, [root, null]);
    if (!reply) this.redraw();
    if (reply && !didNotPass(answer, reply, sequence, number)) await this.runChecks(folder, sequence, rest, root);
  }

  // drawnByNewer is the reply the later asks draw, once no ask is out or waiting.
  private async drawnByNewer(): Promise<StatusReply | undefined> {
    while (this.out > 0 || this.saveTimer) await new Promise(resolve => setTimeout(resolve, 20));
    return this.current?.reply;
  }

  // reveal selects the row without taking the focus from the editor.
  async reveal(node: StatusNode): Promise<void> {
    await Promise.resolve(this.view.reveal(node, { select: true, focus: false, expand: true })).catch(() => undefined);
  }

  // allRows is every row of the tree, depth first.
  allRows(rows: StatusNode[] = this.rows): StatusNode[] {
    return rows.flatMap(row => [row, ...this.allRows(row.children)]);
  }

  // The tree's provider side.
  getTreeItem(node: StatusNode): vscode.TreeItem {
    const item = new vscode.TreeItem(node.label, collapsible[node.folded]);
    item.id = node.id;
    item.description = node.description;
    item.iconPath = iconOf(node);
    item.contextValue = node.step ? 'step' : node.open ? 'hole' : undefined;
    item.command = node.enter || node.open ? { title: 'Open', command: 'sorcerer.status.enter', arguments: [node] } : undefined;
    return item;
  }

  getChildren(node?: StatusNode): StatusNode[] {
    return node ? node.children : this.rows;
  }

  getParent(node: StatusNode): StatusNode | undefined {
    return this.allRows().find(row => row.children.some(child => child.id === node.id));
  }

  // taken draws a reply; a stop is said instead.
  private taken(folder: vscode.WorkspaceFolder, answer: unknown): StatusReply | undefined {
    if (isStop(answer)) {
      void vscode.window.showWarningMessage(answer.stop);
      return undefined;
    }
    const reply = answer as StatusReply;
    this.current = { folder, reply };
    this.redraw();
    return reply;
  }

  // redraw draws the last reply again, with the checks running now and the output kept.
  private redraw(): void {
    const reply = this.current?.reply;
    this.rows = reply ? statusTree(reply, this.checking, this.outputs) : [];
    const heading = reply ? statusHeading(reply) : { title: '', description: '' };
    this.view.title = heading.title || DEFAULT_TITLE;
    this.view.description = heading.description;
    void vscode.commands.executeCommand('setContext', 'sorcerer.status.canStart', reply?.start !== undefined);
    this.changed.fire(undefined);
  }

  private startChecking(key: string): void {
    this.checking.add(key);
    this.outputs.delete(key);
    this.redraw();
  }

  // checkAnswer is what `spellbook.check` said; a thrown failure is said and counts as a stop.
  private async checkAnswer(folder: vscode.WorkspaceFolder, args: unknown[]): Promise<CheckAnswer> {
    try {
      const answer = await this.serverOf(folder)?.run('spellbook.check', args) as CheckAnswer | undefined;
      if (answer?.stop) void vscode.window.showWarningMessage(answer.stop);
      if (answer?.problem) void vscode.window.showWarningMessage(answer.problem);
      return answer ?? { stop: 'no answer' };
    } catch (err) {
      void vscode.window.showWarningMessage(failedText(err));
      return { stop: 'failed' };
    }
  }

  // keepOutput keeps the last lines of a failed check under its step until it is checked again.
  private keepOutput(key: string, answer: CheckAnswer): void {
    if (answer.output_tail && answer.output_tail.length > 0) this.outputs.set(key, answer.output_tail);
  }

  private async showHereQuietly(by: AskedBy): Promise<void> {
    const folder = await folderOfEditor();
    if (folder) await this.ask(folder, [null, fileInHand(folder)], by);
  }

  // saved asks again once the saves of the last moment are over, when the file is in the folder
  // shown and the view is on screen.
  private saved(doc: vscode.TextDocument): void {
    const folder = this.current?.folder;
    if (!folder || !this.view.visible || vscode.workspace.getWorkspaceFolder(doc.uri)?.uri.toString() !== folder.uri.toString()) return;
    this.askSoon();
  }

  // askSoon asks again after a short quiet (a save, an apply).
  askSoon(): void {
    clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => {
      this.saveTimer = undefined;
      void this.refreshNow('view');
    }, SAVE_WAIT_MS);
  }
}

// What `spellbook.check` answers besides the status: why it did not run, or the last lines of a
// failed check.
interface CheckAnswer {
  stop?: string;
  problem?: string | null;
  output_tail?: string[] | null;
}

// didNotPass says whether the check just answered did not pass for the step: it was refused,
// it could not run, or the status now says it failed.
function didNotPass(answer: CheckAnswer, reply: StatusReply, sequence: string, number: number): boolean {
  if (answer.stop || answer.problem) return true;
  const step = reply.flows.find(flow => flow.id === sequence)?.steps.find(each => each.number === number);
  return step?.check?.state === 'failed';
}

// The workspace folder of the file in the editor, or the only folder open; undefined when none.
async function folderOfEditor(): Promise<vscode.WorkspaceFolder | undefined> {
  const editor = vscode.window.activeTextEditor;
  const mine = editor && vscode.workspace.getWorkspaceFolder(editor.document.uri);
  if (mine) return mine;
  const folders = vscode.workspace.workspaceFolders ?? [];
  return folders.length === 1 ? folders[0] : undefined;
}

// fileInHand is the editor's file as a path from the folder's root with `/`, when it is a file
// of that folder.
export function fileInHand(folder: vscode.WorkspaceFolder): string | null {
  const doc = vscode.window.activeTextEditor?.document;
  if (!doc || doc.uri.scheme !== 'file' || vscode.workspace.getWorkspaceFolder(doc.uri)?.uri.toString() !== folder.uri.toString()) return null;
  return relative(folder.uri.fsPath, doc.uri.fsPath).split(sep).join('/');
}

function isStop(answer: unknown): answer is { stop: string } {
  return typeof answer === 'object' && answer !== null && typeof (answer as { stop?: unknown }).stop === 'string';
}

const collapsible = {
  none: vscode.TreeItemCollapsibleState.None,
  collapsed: vscode.TreeItemCollapsibleState.Collapsed,
  expanded: vscode.TreeItemCollapsibleState.Expanded,
};

// The icon of a row: a codicon, in the colour of its state; a dimmed row has the quiet colour.
function iconOfRow(icon: StatusIcon): { id: string; colour?: string } {
  switch (icon) {
    case 'done': return { id: 'pass', colour: 'testing.iconPassed' };
    case 'half': return { id: 'circle-large-filled', colour: 'charts.yellow' };
    case 'todo': return { id: 'circle-large-outline' };
    case 'hole': return { id: 'edit', colour: 'charts.blue' };
    case 'note': return { id: 'info' };
    case 'output': return { id: 'terminal' };
    case 'checkFailed': return { id: 'error', colour: 'testing.iconFailed' };
    case 'problem': return { id: 'warning', colour: 'list.warningForeground' };
    case 'checking': return { id: 'sync~spin' };
  }
}

function iconOf(node: StatusNode): vscode.ThemeIcon {
  const { id, colour } = iconOfRow(node.icon);
  return new vscode.ThemeIcon(id, node.dimmed ? new vscode.ThemeColor('descriptionForeground') : colour ? new vscode.ThemeColor(colour) : undefined);
}

// `spellbook: not running in bistro; see the Output channel "Spellbook"`
function notRunningText(folder: vscode.WorkspaceFolder): string {
  return `spellbook: not running in ${folder.name}; see the Output channel "Spellbook"`;
}

// `spellbook: the status failed: the server stopped`
function failedText(err: unknown): string {
  return `spellbook: the status failed: ${err instanceof Error ? err.message : String(err)}`;
}
