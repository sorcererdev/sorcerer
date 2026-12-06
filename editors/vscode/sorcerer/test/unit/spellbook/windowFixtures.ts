// The server replies kept as files under test/fixtures (captured from the real server, never
// written by hand) as the view model the window draws, for the page and model tests.
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { afterReply, callFor, type FormInput, startState, viewModel, type ViewModel } from '../../../src/spellbook/generateModel';

// the tests run from out/test/unit/spellbook: the fixtures are in the extension's test folder
const FIXTURES = join(__dirname, '..', '..', '..', '..', 'test', 'fixtures');

// fixtureInputs is the `inputs` of the reply kept in the file, e.g. `spellbook_rows/plain`.
export function fixtureInputs(name: string): FormInput[] {
  return (JSON.parse(readFileSync(join(FIXTURES, `${name}.json`), 'utf8')) as { inputs: FormInput[] }).inputs;
}

// fixtureView is the window after the reply in the file: a generator picked, its form drawn.
export function fixtureView(name: string): ViewModel {
  return viewOfInputs(fixtureInputs(name));
}

// viewOfInputs is the same for inputs the test changed (a row dropped from a captured reply).
export function viewOfInputs(inputs: FormInput[]): ViewModel {
  const picked = callFor(startState([{ id: 'g', name: 'G', summary: '' }], []), { pick: 'g' }, null).state;
  return viewModel(afterReply(picked, picked.generation, { given: { version: 1, values: {} }, inputs, plan_inputs: {} }));
}
