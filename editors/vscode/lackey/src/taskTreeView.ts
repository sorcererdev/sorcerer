import { fileURLToPath } from 'node:url';
import * as vscode from 'vscode';
import { saveListed } from './save';
import { parseTaskView, taskTree, type TaskNode, type TaskView } from './taskView';

const VIEW = 'lackey.task';

// TaskTreeView is lackey's task in the explorer side bar: a tree of the five rows `taskTree`
// makes (header, Steps, Question, Files, Journal), drawn from the last `sorcerer/task` and
// redrawn on each one. It shows one task: the one going, else the last. The header's clock is
// ticked here once a second while the agent runs. Its commands (open, diff, save, save all,
// question, journal, stop) are in registerTaskView.
export class TaskTreeView implements vscode.TreeDataProvider<TaskNode>, vscode.Disposable {
  private task: TaskView | undefined;
  // the workspace folder whose server sent the task
  private from: string | undefined;
  private roots: TaskNode[] = [];
  private clock: ReturnType<typeof setInterval> | undefined;
  private readonly changed = new vscode.EventEmitter<TaskNode | undefined>();
  readonly onDidChangeTreeData = this.changed.event;
  private readonly view = vscode.window.createTreeView<TaskNode>(VIEW, { treeDataProvider: this, showCollapseAll: true });

  // `spell` is a server's uri as VS Code spells the document (see spelledAsVsCode).
  constructor(readonly spell: (uri: string) => string) {}

  // show draws a task from the folder's server; the ended view of an older task does not
  // replace the task going.
  show(task: TaskView, from: string): void {
    const current = this.task;
    if (current && current.task !== task.task && current.standing !== 'ended' && task.standing === 'ended') return;
    this.task = task;
    this.from = from;
    this.redraw();
  }

  // clear takes the task away when it came from that folder's server, which has stopped.
  clear(from: string): void {
    if (this.from !== from) return;
    this.task = undefined;
    this.from = undefined;
    this.redraw();
  }

  current(): TaskView | undefined {
    return this.task;
  }

  // rows is what the tree draws now, for the end-to-end tests.
  rows(): TaskNode[] {
    return this.roots;
  }

  reveal(): Thenable<void> {
    return vscode.commands.executeCommand(`${VIEW}.focus`);
  }

  getChildren(node?: TaskNode): TaskNode[] {
    return node ? node.children : this.roots;
  }

  getTreeItem(node: TaskNode): vscode.TreeItem {
    const state = { expanded: vscode.TreeItemCollapsibleState.Expanded, collapsed: vscode.TreeItemCollapsibleState.Collapsed, none: vscode.TreeItemCollapsibleState.None }[node.open];
    const item = new vscode.TreeItem(node.label, state);
    item.id = node.id;
    item.description = node.description;
    item.tooltip = node.tooltip;
    item.iconPath = node.icon ? new vscode.ThemeIcon(node.icon) : undefined;
    item.contextValue = node.kind === 'file' ? `lackeyFile.${node.context}` : `lackey.${node.kind}`;
    item.command = this.clickOn(node);
    return item;
  }

  dispose(): void {
    if (this.clock) clearInterval(this.clock);
    this.view.dispose();
    this.changed.dispose();
  }

  private redraw(): void {
    this.roots = this.task ? taskTree(this.task, Date.now()) : [];
    this.keepClock();
    this.changed.fire(undefined);
    void vscode.commands.executeCommand('setContext', 'lackey.taskRunning', this.runs());
    void vscode.commands.executeCommand('setContext', 'lackey.taskUnsaved', this.task?.files.some(file => file.saved === 'unsaved') ?? false);
  }

  private runs(): boolean {
    return this.task?.state === 'running' || this.task?.state === 'asking';
  }

  // the clock ticks while the agent runs; only the header is redrawn
  private keepClock(): void {
    if (this.runs() && !this.clock) this.clock = setInterval(() => this.tick(), 1000);
    if (!this.runs() && this.clock) {
      clearInterval(this.clock);
      this.clock = undefined;
    }
  }

  private tick(): void {
    if (!this.task || this.roots.length === 0) return;
    const header = this.roots[0];
    header.description = taskTree(this.task, Date.now())[0].description;
    this.changed.fire(header);
  }

  // a click opens what the row is about: a file at its first changed line, the question where
  // it is, the header at the instruction
  private clickOn(node: TaskNode): vscode.Command | undefined {
    const place = node.file ?? node.at;
    if (!place) return undefined;
    const command = node.kind === 'ask' ? 'lackey.task.goToQuestion' : 'lackey.task.open';
    return { title: 'Open', command, arguments: [node] };
  }
}

// registerTaskView makes the commands of the task view and the keys that reveal it.
export function registerTaskView(context: vscode.ExtensionContext, view: TaskTreeView): void {
  const say = (text: string) => vscode.window.setStatusBarMessage(text, 4000);
  const command = (name: string, run: (node: TaskNode | undefined) => unknown) =>
    context.subscriptions.push(vscode.commands.registerCommand(`lackey.task.${name}`, run));
  command('show', () => show(view, say));
  command('open', node => node && openAt(view, node.file ?? node.at));
  command('goToQuestion', () => withTask(view, say, task => task.question ? vscode.commands.executeCommand('lackey.goToQuestion') : say('lackey: no open question')));
  command('diff', node => showDiff(view, node, say));
  command('save', node => saveFiles(view, node?.file ? [node.file.uri] : [], say));
  command('saveAll', () => saveFiles(view, unsavedUris(view), say));
  command('journal', () => withTask(view, say, task => vscode.commands.executeCommand('lackey.journal', task.task)));
  command('stop', () => withTask(view, say, task => stop(task, say)));
}

// show reveals the view; a window that has seen no task yet (opened cold, a task waiting from
// before) asks the server once with `lackey.taskState`.
async function show(view: TaskTreeView, say: (text: string) => void): Promise<void> {
  if (!view.current()) {
    const asked = await vscode.commands.executeCommand<unknown>('lackey.taskState').then(undefined, () => undefined);
    const task = parseTaskView(asked);
    if (task) view.show(task, 'asked');
  }
  if (!view.current()) say('lackey: no task');
  await view.reveal();
}

async function openAt(view: TaskTreeView, place: { uri: string; line: number } | undefined): Promise<void> {
  if (!place) return;
  const at = new vscode.Position(place.line, 0);
  await vscode.commands.executeCommand('vscode.open', vscode.Uri.parse(view.spell(place.uri)), { selection: new vscode.Range(at, at) });
}

// the diff of a file: the text before the task against now (the server's *Show diff*)
async function showDiff(view: TaskTreeView, node: TaskNode | undefined, say: (text: string) => void): Promise<void> {
  const task = view.current();
  if (!task || !node?.file) return;
  if (node.context === 'lost') return say("lackey: this file's change is lost; there is no diff to show");
  await vscode.commands.executeCommand('lackey.showDiff', task.task, fileURLToPath(node.file.uri));
}

function unsavedUris(view: TaskTreeView): string[] {
  return view.current()?.files.filter(file => file.saved === 'unsaved').map(file => file.uri) ?? [];
}

// saveFiles saves the listed files, an ordinary save: the server sees it as any other and keeps
// the task once every file is saved.
async function saveFiles(view: TaskTreeView, uris: string[], say: (text: string) => void): Promise<void> {
  const wanted = uris.filter(uri => unsavedUris(view).includes(uri));
  if (wanted.length === 0) return say(nothingToSayOf(view, uris));
  if (await saveListed(wanted, vscode.workspace.textDocuments, view.spell) === 0) say('lackey: no unsaved text of the task is open in the editor');
}

// why a save did nothing: the file was closed unsaved (its change is lost), or is saved already
function nothingToSayOf(view: TaskTreeView, uris: string[]): string {
  const file = view.current()?.files.find(file => file.uri === uris[0]);
  if (file?.saved === 'closedUnsaved') return `lackey: ${file.relative} was closed without saving: the task's change is lost, there is nothing to save`;
  if (file?.saved === 'saved') return `lackey: ${file.relative} is saved`;
  return 'lackey: no file to save';
}

async function withTask(view: TaskTreeView, say: (text: string) => void, run: (task: TaskView) => unknown): Promise<void> {
  const task = view.current();
  if (!task) return say('lackey: no task');
  await run(task);
}

async function stop(task: TaskView, say: (text: string) => void): Promise<void> {
  if (task.state !== 'running' && task.state !== 'asking') return say('lackey: this task is not running');
  await vscode.commands.executeCommand('lackey.stop', task.task);
}
