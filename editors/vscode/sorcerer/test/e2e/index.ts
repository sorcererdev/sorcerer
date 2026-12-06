import { join } from 'node:path';
import Mocha from 'mocha';

// run loads the test file run.ts launched this VS Code for (SORCERER_E2E_TEST_FILE: `scry` loads
// scry.test.js beside this file) into mocha inside VS Code.
export function run(): Promise<void> {
  const testFile = process.env.SORCERER_E2E_TEST_FILE ?? 'scry';
  const mocha = new Mocha({ ui: 'bdd', timeout: 300_000, color: true });
  mocha.addFile(join(__dirname, `${testFile}.test.js`));
  return new Promise((res, rej) => mocha.run(failures => (failures ? rej(new Error(`${failures} failed`)) : res())));
}
