import { randomBytes } from 'node:crypto';
import * as vscode from 'vscode';
import { Latest } from '../shared/latest';
import {
  afterReply, callFor, type GeneratorEntry, type GenerateState, nextCall, type OnPanelClosed, onPanelClosed, openOn, type PageEvent, pageEventOf, planCall, plansNoLongerShown, type ServerCall,
  startState, viewModel, type ViewModel,
} from './generateModel';
import { formHtml, pageHtml } from './generatePage';
import { type ApplyReply, type Asker, type GeneratorRow, type Given, refusedText, type Server, withInputs } from './newFlow';
import type { Plan } from './plan';
import type { PlanPreviews } from './planPreview';
import { remembered } from './recentGenerators';

// The generator window: a webview panel in the editor area, drawn from the state in
// generateModel.ts. The extension holds the state, so the panel needs no
// `retainContextWhenHidden`: shown again, the page is drawn anew from it.

const PANEL = 'sorcerer.generate';
// the workspaceState key of the generators applied lately here, the latest first
const RECENT = 'sorcerer.spellbook.recentGenerators';
// how long the plan waits after the last change of the form
const PLAN_WAIT_MS = 250;

// What the end-to-end tests drive the window with: the page's events, posted as the page would,
// the view model drawn now, a promise that ends once a window is open and nothing is out or
// waiting, and a way to show the panel again.
export interface GenerateTestApi {
  post(event: PageEvent): Promise<void>;
  viewModel(): ViewModel | undefined;
  // the page the panel was last given whole (when it opened, and each time it was shown again)
  html(): string | undefined;
  settled(): Promise<void>;
  reveal(): void;
}

// What a window is opened for: the folder and its server, the generator and inputs given (the
// status view's also leaves the first hole's file closed), the editor's file (from the root,
// with `/`), how to tell the person something, and the prompts to run instead when the server
// turns out not to answer the window's commands.
export interface WindowRequest {
  folder: vscode.WorkspaceFolder;
  server: Server;
  given: Given;
  here: string | null;
  say: Asker['say'];
  fallBack: () => Promise<ApplyReply | undefined>;
}

// How a window ended: applied (with the apply's reply), closed (nothing), or handed to the prompts.
type WindowEnd = { applied: ApplyReply } | { closed: true } | { fallBack: true };

// GenerateWindow opens the window, one at a time, and binds `sorcerer.generate.apply` (ctrl+s
// while the panel is active) to its Apply.
export class GenerateWindow implements vscode.Disposable {
  private open: OpenWindow | undefined;

  constructor(private readonly context: vscode.ExtensionContext, private readonly previews: PlanPreviews) {
    context.subscriptions.push(vscode.commands.registerCommand('sorcerer.generate.apply', () => this.open?.handle({ apply: true })), this);
  }

  dispose(): void {
    this.open?.close();
  }

  // run opens the window and answers once it ends: the apply's reply, or undefined when it was
  // closed. A window already open is closed first. When the server does not answer the window's
  // commands (an older spellbook), the prompts run instead and their answer is returned.
  async run(request: WindowRequest): Promise<ApplyReply | undefined> {
    this.open?.close();
    const generators = await generatorsOf(request);
    if (!generators) return undefined;
    // another run may have opened its window while this one asked for the generators
    this.open?.close();
    const window = new OpenWindow(this.context, this.previews, request, generators);
    this.open = window;
    const end = await window.ended;
    if (this.open === window) this.open = undefined;
    if ('fallBack' in end) return request.fallBack();
    return 'applied' in end ? end.applied : undefined;
  }

  readonly test: GenerateTestApi = {
    post: async event => this.open?.handle(event),
    viewModel: () => this.open?.view(),
    html: () => this.open?.html(),
    settled: async () => {
      while (!this.open?.isSettled()) await new Promise(resolve => setTimeout(resolve, 20));
    },
    reveal: () => this.open?.reveal(),
  };
}

// generatorsOf is the project's generators (a sequence is not one), or undefined when they
// could not be had (said).
async function generatorsOf(request: WindowRequest): Promise<GeneratorEntry[] | undefined> {
  try {
    return withInputs(await request.server.run('spellbook.generators', []) as GeneratorRow[]);
  } catch (err) {
    request.say('error', failedText('spellbook.generators', err));
    return undefined;
  }
}

// One open window: its panel, its state, and the calls it has out.
class OpenWindow {
  private state: GenerateState;
  private readonly panel: vscode.WebviewPanel;
  // the calls out and the plan's wait, for the tests' `settled`
  private busy = 0;
  private visible = true;
  // the form the page shows, as last posted or set
  private posted: string | undefined;
  private closed = false;
  // set when the panel was closed while the apply was out (`end with the apply`); undefined
  // while the panel is open
  private closedDuringApply: OnPanelClosed | undefined;
  private readonly planTickets = new Latest();
  // the plans whose files were shown, whose previews close with the window
  private readonly shownPlans = new Set<string>();
  private finish!: (end: WindowEnd) => void;
  readonly ended = new Promise<WindowEnd>(resolve => { this.finish = resolve; });

  // The window opens on the generator given, if any, and else on the list.
  constructor(private readonly context: vscode.ExtensionContext, private readonly previews: PlanPreviews,
    private readonly request: WindowRequest, generators: GeneratorEntry[]) {
    this.state = startState(generators, context.workspaceState.get<string[]>(RECENT) ?? [], request.given.openFirstHole);
    this.panel = vscode.window.createWebviewPanel(PANEL, 'Generate', vscode.ViewColumn.Active,
      { enableScripts: true, localResourceRoots: [vscode.Uri.joinPath(context.extensionUri, 'media')] });
    this.posted = formHtml(this.view());
    this.panel.webview.html = this.page();
    this.panel.webview.onDidReceiveMessage(message => {
      const event = pageEventOf(message);
      if (event) this.handle(event);
    });
    this.panel.onDidChangeViewState(({ webviewPanel }) => this.shownAgain(webviewPanel.visible));
    this.panel.onDidDispose(() => this.panelClosed());
    const { generator, inputs } = request.given;
    if (generator) this.dispatch(openOn(this.state, generator, inputs ?? {}, request.here));
  }

  // handle does what a page event says: closing and showing a file are the panel's, the rest
  // goes through the model. An Apply that left the form with no plan is asked the plan at once.
  handle(event: PageEvent): void {
    if (this.closed || this.closedDuringApply) return;
    if ('close' in event) return this.close();
    if ('showFile' in event) return void this.showFile(event.showFile);
    this.dispatch(callFor(this.state, event, this.request.here));
    if ('apply' in event) this.askPlanIfDue();
  }

  view(): ViewModel {
    return viewModel(this.state);
  }

  isSettled(): boolean {
    return this.busy === 0;
  }

  reveal(): void {
    this.panel.reveal();
  }

  // close closes the panel; a window whose apply is out still ends with the apply's reply
  // (panelClosed).
  close(): void {
    this.panel.dispose();
  }

  // panelClosed ends the window as closed, unless its apply is out: the files are being written,
  // and the window ends with the apply's reply (send), with nothing drawn.
  private panelClosed(): void {
    this.visible = false;
    const ends = onPanelClosed(this.state);
    if (ends === 'end with the apply') this.closedDuringApply = ends;
    else this.ending({ closed: true });
  }

  // dispatch takes the model's new state, draws it when it changed, and sends its call.
  private dispatch(change: { state: GenerateState; call?: ServerCall }): void {
    const changed = change.state !== this.state;
    this.state = change.state;
    if (changed) this.draw();
    if (change.call) void this.send(change.call);
  }

  // send sends one call and takes its reply:
  // 1. a server that does not answer the window's commands hands the window to the prompts;
  // 2. an apply that wrote the files ends the window;
  // 3. any other reply goes through the model (which drops one overtaken); a window whose panel
  //    was closed during its apply then ends; else the previews of a plan no longer shown close,
  //    a form newly drawn has its plan asked after the wait, and the call that waited for this
  //    reply is sent.
  private async send(call: ServerCall): Promise<void> {
    const generation = this.state.generation;
    this.busy += 1;
    const reply = await replyTo(this.request.server, call);
    this.busy -= 1;
    if (this.closed) return;
    if (reply === OLDER_SERVER) return this.ending({ fallBack: true });
    if (call.command === 'spellbook.apply' && generation === this.state.generation && isApplied(reply)) return this.applied(reply);
    const drawnBefore = this.state.formDrawn;
    this.state = afterReply(this.state, generation, reply);
    if (this.closedDuringApply) return this.endedWithoutItsPanel();
    this.forgetOlderPreviews();
    this.draw();
    if (this.state.formDrawn !== drawnBefore) this.planSoon();
    this.dispatch(nextCall(this.state, this.request.here));
  }

  // askPlanIfDue asks the plan now when the form drawn has none (Apply on a plan that stopped,
  // or pressed inside the 250 ms wait); the wait then finds nothing due.
  private askPlanIfDue(): void {
    const asked = planCall(this.state);
    if (asked) this.dispatch(asked);
  }

  // forgetOlderPreviews closes the preview tabs of the plans the window no longer shows.
  private forgetOlderPreviews(): void {
    for (const id of plansNoLongerShown(this.state, [...this.shownPlans])) {
      this.shownPlans.delete(id);
      void this.previews.forget(id);
    }
  }

  // planSoon asks the plan once the form has been quiet for 250 ms (a later change takes a newer
  // ticket, and this wait then asks nothing).
  private planSoon(): void {
    const ticket = this.planTickets.ask();
    this.busy += 1;
    setTimeout(() => {
      this.busy -= 1;
      const asked = !this.closed && this.planTickets.isNewest(ticket) ? planCall(this.state) : undefined;
      if (asked) this.dispatch(asked);
    }, PLAN_WAIT_MS);
  }

  // applied remembers the generator as the latest applied here, says a file the apply refused
  // to write, and ends the window with the reply.
  private applied(reply: ApplyReply): void {
    const picked = this.state.picked;
    if (picked) void this.context.workspaceState.update(RECENT, remembered(this.context.workspaceState.get<string[]>(RECENT) ?? [], picked));
    if (reply.refused) this.request.say('warn', refusedText(reply.refused));
    this.ending({ applied: reply });
  }

  // endedWithoutItsPanel ends a window closed during its apply once the apply stopped: the
  // sentence has no page to show on, so it is said.
  private endedWithoutItsPanel(): void {
    const plan = this.state.plan;
    if (plan && 'stop' in plan) this.request.say('warn', plan.stop);
    this.ending({ closed: true });
  }

  private ending(end: WindowEnd): void {
    if (this.closed) return;
    this.closed = true;
    this.finish(end);
    this.panel.dispose();
    for (const plan of this.shownPlans) void this.previews.forget(plan);
  }

  // showFile shows a file of the plan on screen in the column beside the window.
  private async showFile(path: string): Promise<void> {
    const plan = this.state.plan;
    if (!plan || 'stop' in plan) return;
    this.shownPlans.add(plan.id);
    await this.previews.showOneFile(plan as Plan, path, this.request.folder.uri);
  }

  // draw posts the form to the page while it is on screen (a hidden page has no DOM; it is
  // drawn anew when shown), unless the page has that form already.
  private draw(): void {
    if (this.closed || !this.visible) return;
    const view = this.view();
    const form = formHtml(view);
    if (form === this.posted) return;
    this.posted = form;
    void this.panel.webview.postMessage({ form, focus: view.focus, cell: view.focusCell });
  }

  // shownAgain draws the whole page from the state when the panel comes back on screen: the
  // form, the values, the focus and the plan as they were.
  private shownAgain(visible: boolean): void {
    const cameBack = visible && !this.visible;
    this.visible = visible;
    if (!cameBack || this.closed) return;
    this.posted = formHtml(this.view());
    this.panel.webview.html = this.page();
  }

  // the page as last set on the panel (the tests check what a panel shown again is drawn from)
  html(): string {
    return this.panel.webview.html;
  }

  private page(): string {
    const webview = this.panel.webview;
    const media = (name: string) => webview.asWebviewUri(vscode.Uri.joinPath(this.context.extensionUri, 'media', name)).toString();
    return pageHtml(this.view(), randomBytes(16).toString('hex'), webview.cspSource, media('generate.js'), media('generate.css'));
  }
}

// The reply of a server that does not answer the window's commands.
const OLDER_SERVER = Symbol('older server');

// replyTo is the server's reply to the call. A failed request, or no reply, is a stop that says
// so, and the window keeps its form. A form edit the server refuses as a command it does not
// have, or answers with neither a form nor a stop, means a spellbook older than
// `spellbook.formEdit` (the handshake said otherwise, so this is only a safety net).
async function replyTo(server: Server, call: ServerCall): Promise<unknown> {
  const formEdit = call.command === 'spellbook.formEdit';
  try {
    const reply = await server.run(call.command, call.arguments);
    if (formEdit && reply !== null && reply !== undefined && !isStop(reply) && !isForm(reply)) return OLDER_SERVER;
    return reply ?? { stop: failedText(call.command, 'no reply') };
  } catch (err) {
    if (formEdit && isUnknownCommand(err)) return OLDER_SERVER;
    return { stop: failedText(call.command, err) };
  }
}

// How a spellbook answers a command it does not have (`execute` in the server's
// `adapters/lsp/commands.rs`, the same since before `formEdit`): InvalidParams, `no command <id>`.
const INVALID_PARAMS = -32602;
const NO_FORM_EDIT = 'no command spellbook.formEdit';

function isUnknownCommand(err: unknown): boolean {
  const error = err as { code?: unknown; message?: unknown } | null;
  return typeof error === 'object' && error !== null && error.code === INVALID_PARAMS && error.message === NO_FORM_EDIT;
}

function isStop(reply: unknown): reply is { stop: string } {
  return typeof reply === 'object' && reply !== null && typeof (reply as { stop?: unknown }).stop === 'string';
}

function isForm(reply: unknown): boolean {
  return typeof reply === 'object' && reply !== null && 'given' in reply && Array.isArray((reply as { inputs?: unknown }).inputs);
}

function isApplied(reply: unknown): reply is ApplyReply {
  return typeof reply === 'object' && reply !== null && Array.isArray((reply as ApplyReply).written);
}

// `spellbook: spellbook.plan failed: the server stopped`
function failedText(command: string, err: unknown): string {
  return `spellbook: ${command} failed: ${err instanceof Error ? err.message : String(err)}`;
}

