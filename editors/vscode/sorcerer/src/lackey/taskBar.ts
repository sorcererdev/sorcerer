import * as vscode from 'vscode';
import type { Working } from '../shared/inline';
import { taskStatusText, type TaskStatus } from './taskStatus';

// TaskBar says lackey's running task in the status bar, in place of the units being worked on,
// from `sorcerer/task`: its title, the server's sentence and a clock ticked here once a second
// from the task's start, in the warning colour while it waits for the person's answer; a click
// opens the task view. Once the task ends the status bar goes back to the units.
export class TaskBar implements vscode.Disposable {
  private task: TaskStatus | undefined;
  private clock: ReturnType<typeof setInterval> | undefined;

  constructor(private readonly working: Working) {}

  // show replaces the task said; one that has ended is no longer said.
  show(task: TaskStatus): void {
    this.task = task.standing === 'ended' ? undefined : task;
    this.keepClock();
    this.say();
  }

  clear(): void {
    this.task = undefined;
    this.keepClock();
    this.say();
  }

  dispose(): void {
    this.clear();
  }

  private say(): void {
    const task = this.task;
    const text = task && taskStatusText(task, Date.now());
    if (!task || text === undefined) return this.working.say(undefined);
    this.working.say({ text, command: SHOW_THE_TASK, warning: task.standing === 'waitingForAnswer' });
  }

  // the clock ticks exactly while a task is said
  private keepClock(): void {
    if (this.task && !this.clock) this.clock = setInterval(() => this.say(), 1000);
    if (!this.task && this.clock) {
      clearInterval(this.clock);
      this.clock = undefined;
    }
  }
}

// showTheTask is the status bar's click: it opens the task view (its header goes to the
// instruction's line).
const SHOW_THE_TASK: vscode.Command = { title: 'Show the task', command: 'lackey.task.show' };
