import { execFile } from 'node:child_process';
import * as vscode from 'vscode';
import { doctorRuns, type DoctorRun, setupHeaderText } from './shared/setupCheck';
import type { Start, Tool } from './shared/tools';
import { folderHere } from './spellbook/asker';

// What the check goes by: how each tool started in this window and the binary it found.
export interface Setup {
  starts: { tool: Tool; start: Start }[];
  binaries: Record<Tool, string | undefined>;
}

// registerCheckSetup makes Sorcerer: Check the setup (`sorcerer.checkSetup`): in the `Sorcerer`
// output channel, a line for each tool saying which binary it runs or why it does not, and for
// each tool that runs, what its `doctor` printed in the folder here.
export function registerCheckSetup(context: vscode.ExtensionContext, setup: Setup): void {
  const channel = vscode.window.createOutputChannel('Sorcerer');
  context.subscriptions.push(channel, vscode.commands.registerCommand('sorcerer.checkSetup', () => checkSetup(channel, setup)));
}

// checkSetup writes each tool's header, then the answer of its doctor, and shows the channel
async function checkSetup(channel: vscode.OutputChannel, setup: Setup): Promise<void> {
  const folder = await folderHere();
  channel.clear();
  channel.show(true);
  const runs = doctorRuns(setup.starts, setup.binaries);
  for (const { tool, start } of setup.starts) {
    channel.appendLine(setupHeaderText(tool, setup.binaries[tool], start));
    const run = runs.find(found => found.tool === tool);
    if (run) channel.appendLine(await doctorText(run, folder?.uri.fsPath));
  }
}

// doctorText is what the doctor printed, indented under its header, or why it could not run
function doctorText(run: DoctorRun, cwd: string | undefined): Promise<string> {
  return new Promise(resolve => {
    execFile(run.binary, run.args, { cwd }, (err, stdout, stderr) => {
      const printed = `${stdout}${stderr}`.trimEnd();
      const indented = printed === '' ? '' : printed.split('\n').map(line => `  ${line}`).join('\n');
      resolve(err && printed === '' ? `  ${run.tool} doctor could not run: ${err.message}` : indented);
    });
  });
}
