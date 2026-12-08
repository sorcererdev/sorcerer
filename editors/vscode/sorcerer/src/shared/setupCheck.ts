// Check the setup's pure part (no editor code, so node's test runner covers it): which tools get
// a `doctor` run, and the line that heads each tool's answer. setupCheckCommand.ts runs it.
import { ownOldExtension, type Start, type Tool } from './tools';

// One `<tool> doctor` to run.
export interface DoctorRun {
  tool: Tool;
  binary: string;
  args: ['doctor'];
}

// doctorRuns is the doctors to run: one for each tool that runs here and has a binary. A tool
// that is off, blocked by its old extension, or waiting for its download has none to run.
//
// Example: scry running from `/usr/local/bin/scry` and conjure off give one run, scry's.
export function doctorRuns(starts: readonly { tool: Tool; start: Start }[], binaries: Partial<Record<Tool, string>>): DoctorRun[] {
  return starts.flatMap(({ tool, start }) => {
    const binary = binaries[tool];
    return start === 'run' && binary !== undefined ? [{ tool, binary, args: ['doctor'] as ['doctor'] }] : [];
  });
}

// setupHeaderText is the one line that heads a tool in the check: the binary it runs, or why it
// does not run.
//
// Example: `scry: /usr/local/bin/scry`, or `conjure: off`.
export function setupHeaderText(tool: Tool, binary: string | undefined, start: Start): string {
  switch (start) {
    case 'run': return `${tool}: ${binary ?? 'no binary'}`;
    case 'offerDownload': return `${tool}: not found; its download is offered`;
    case 'blockedByOldExtension': return `${tool}: not started, ${ownOldExtension(tool).name} is still running (update or uninstall it)`;
    case 'skip': return binary !== undefined ? `${tool}: off` : `${tool}: off, or not installed (set sorcerer.${tool}.enabled to "on" to be offered its download)`;
  }
}
