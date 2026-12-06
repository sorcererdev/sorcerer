import * as vscode from 'vscode';
import { ExecuteCommandRequest, type LanguageClient } from 'vscode-languageclient/node';
import { modelDocument } from './modelView';

// The scheme of the documents that show what spellbook read.
const SCHEME = 'spellbook-model';

// registerModelDocument makes `spellbook.model`, which the server's code action "what I read"
// runs with the name or the path of an aggregate: the answer is shown as a read-only document
// beside the code, the problems in the warning colour, and a sentence when there is nothing to
// show. The server is asked not to show the answer as a message as well. With no argument (from
// the palette) the file of the active editor is asked about. `clientFor` is the running server
// of a folder.
export function registerModelDocument(context: vscode.ExtensionContext, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined): void {
  const documents = new Map<string, string>();
  const problems = vscode.window.createTextEditorDecorationType({ color: new vscode.ThemeColor('editorWarning.foreground') });
  const changed = new vscode.EventEmitter<vscode.Uri>();
  const provider: vscode.TextDocumentContentProvider = {
    onDidChange: changed.event,
    provideTextDocumentContent: uri => documents.get(uri.toString()) ?? '',
  };
  context.subscriptions.push(
    problems,
    changed,
    vscode.workspace.registerTextDocumentContentProvider(SCHEME, provider),
    vscode.commands.registerCommand('spellbook.model', (asked?: string) => showModel(asked, clientFor, documents, changed, problems)),
  );
}

// showModel asks the server what it read and shows the answer
async function showModel(asked: string | undefined, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined,
  documents: Map<string, string>, changed: vscode.EventEmitter<vscode.Uri>, problems: vscode.TextEditorDecorationType): Promise<void> {
  const found = askedOf(asked, clientFor);
  if (typeof found === 'string') {
    void vscode.window.showWarningMessage(found);
    return;
  }
  const reply = await found.client.sendRequest(ExecuteCommandRequest.type, { command: 'spellbook.model', arguments: [found.asked, false] })
    .catch(err => ({ stop: `spellbook: spellbook.model failed: ${err instanceof Error ? err.message : String(err)}` }));
  const view = modelDocument(reply);
  if ('say' in view) {
    void vscode.window.showInformationMessage(view.say);
    return;
  }
  const uri = vscode.Uri.from({ scheme: SCHEME, path: `/${view.title}` });
  documents.set(uri.toString(), view.text);
  const document = await vscode.workspace.openTextDocument(uri);
  // a document already open keeps its old text until the provider says it changed
  changed.fire(uri);
  await textIs(document, view.text);
  const editor = await vscode.window.showTextDocument(document, { viewColumn: vscode.ViewColumn.Beside, preview: false });
  editor.setDecorations(problems, view.problemLines.map(line => document.lineAt(line).range));
}

// textIs waits (at most 5 s) until the document holds the text, so the problem lines are drawn on the new lines.
async function textIs(document: vscode.TextDocument, text: string): Promise<void> {
  for (let waited = 0; document.getText() !== text && waited < 5000; waited += 50) await new Promise(r => setTimeout(r, 50));
}

// askedOf is what to ask and the server to ask: the argument, else the file of the active editor
// (as a path from its folder); or a sentence saying why there is nothing to ask.
function askedOf(asked: string | undefined, clientFor: (folder: vscode.WorkspaceFolder) => LanguageClient | undefined): { asked: string; client: LanguageClient } | string {
  const uri = vscode.window.activeTextEditor?.document.uri;
  const folder = (uri && vscode.workspace.getWorkspaceFolder(uri)) ?? vscode.workspace.workspaceFolders?.find(f => clientFor(f));
  const client = folder && clientFor(folder);
  if (!client) return 'spellbook: no server is running for this file';
  if (asked !== undefined) return { asked, client };
  if (!uri || uri.scheme !== 'file') return 'spellbook: open the file whose model you want to see';
  return { asked: vscode.workspace.asRelativePath(uri, false), client };
}
