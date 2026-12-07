import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { doctorRuns, setupHeaderText } from '../../../src/shared/setupCheck';

test('only_tools_that_run_get_a_doctor', () => {
  const starts = [
    { tool: 'scry' as const, start: 'run' as const },
    { tool: 'conjure' as const, start: 'skip' as const },
    { tool: 'spellbook' as const, start: 'blockedByOldExtension' as const },
    { tool: 'lackey' as const, start: 'run' as const },
  ];
  const binaries = { scry: '/usr/local/bin/scry', conjure: '/usr/local/bin/conjure', spellbook: '/usr/local/bin/spellbook', lackey: '/opt/lackey' };
  assert.deepEqual(doctorRuns(starts, binaries), [
    { tool: 'scry', binary: '/usr/local/bin/scry', args: ['doctor'] },
    { tool: 'lackey', binary: '/opt/lackey', args: ['doctor'] },
  ]);
});

test('a_tool_that_runs_with_no_binary_found_gets_no_doctor', () => {
  assert.deepEqual(doctorRuns([{ tool: 'scry', start: 'offerDownload' }, { tool: 'conjure', start: 'run' }], {}), []);
});

test('a_tool_off_or_blocked_says_why_in_one_line', () => {
  assert.equal(setupHeaderText('scry', '/usr/local/bin/scry', 'run'), 'scry: /usr/local/bin/scry');
  assert.equal(setupHeaderText('conjure', '/usr/local/bin/conjure', 'skip'), 'conjure: off');
  assert.equal(setupHeaderText('conjure', undefined, 'skip'), 'conjure: off, or not installed (set sorcerer.conjure.enabled to "on" to be offered its download)');
  assert.equal(setupHeaderText('spellbook', undefined, 'offerDownload'), 'spellbook: not found; its download is offered');
  assert.equal(setupHeaderText('scry', '/usr/local/bin/scry', 'blockedByOldExtension'),
    'scry: not started, the old "Scry" extension is still running (update or uninstall it)');
});
