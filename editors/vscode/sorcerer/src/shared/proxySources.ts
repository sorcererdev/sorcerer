import * as vscode from 'vscode';
import { proxySourcesOf, type ProxySources } from './proxy';

// currentProxySources is what a download's proxy is chosen from in this window: VS Code's
// version and `http.*` settings, and the environment VS Code was started in (see proxySourcesOf).
export function currentProxySources(): ProxySources {
  return proxySourcesOf(vscode.workspace.getConfiguration('http'), process.env, vscode.version);
}
