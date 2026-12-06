import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs';
import { createServer, type Server } from 'node:http';
import { type AddressInfo } from 'node:net';
import { homedir, tmpdir } from 'node:os';
import { delimiter, join, resolve } from 'node:path';
import { runTests } from '@vscode/test-electron';
import { assetFor, tarProgram, targetFor } from '../../src/shared/download';
import type { Tool } from '../../src/shared/shared';

// the tests run from out/test/e2e: the extension's folder is three up, the workspace three above that
const ROOT = resolve(__dirname, '../../..');
const REPO = resolve(ROOT, '../../..');
const TARGET = join(REPO, 'target', 'debug');
const EXE = process.platform === 'win32' ? '.exe' : '';
const SCRY_EXE = process.platform === 'win32' ? 'scry.exe' : 'scry';
const TOOLS: readonly Tool[] = ['scry', 'conjure', 'spellbook', 'lackey'];
const REGION_FILE = join(REPO, 'corpus', 'spellbook', 'bistro', 'base', 'src', 'bistro', 'booking', 'commands', '__init__.py');

// The suites, each in a VS Code of its own (a tool finds its binary once, when it starts), with
// only its own tool on: `scry` against the fake server, `scry-download` against the real scry
// served as a local release, `conjure` and `lackey` against the real servers with a fake
// `claude`, `spellbook` against the real server on spellbook's bistro corpus. SORCERER_E2E_SUITES
// picks some (comma-separated); the default is all five. Binaries that are not the workspace's
// target/debug builds are named by SCRY_E2E_BINARY, CONJURE_E2E_BINARY, CONJURE_E2E_FAKE_CLAUDE,
// SPELLBOOK_E2E_BINARY, LACKEY_E2E_BINARY and LACKEY_E2E_FAKE_CLAUDE.
const SUITES: Record<string, (base: string) => Promise<void>> = {
  scry: scrySuite,
  'scry-download': scryDownloadSuite,
  conjure: conjureSuite,
  spellbook: spellbookSuite,
  lackey: lackeySuite,
};

async function main(): Promise<void> {
  dropModelKeys();
  const chosen = (process.env.SORCERER_E2E_SUITES ?? Object.keys(SUITES).join(',')).split(',').map(s => s.trim()).filter(s => s !== '');
  for (const suite of chosen) {
    if (!SUITES[suite]) throw new Error(`no e2e suite ${suite}; the suites are ${Object.keys(SUITES).join(', ')}`);
    // the native realpath: it spells a Windows short name (RUNNER~1) as the server will
    const base = realpathSync.native(mkdtempSync(join(tmpdir(), 'sc-e2e-')));
    try {
      await SUITES[suite](base);
    } finally {
      rmSync(base, { recursive: true, force: true, maxRetries: 5 });
    }
  }
}

// A key exported in the person's shell must not reach a server (no test calls a model): this
// process's environment is passed on to VS Code and from it to the server, so the known keys
// are dropped here, and --force-disable-user-env keeps VS Code (on macOS and Linux) from
// running the login shell and taking the keys back from its profile.
const MODEL_KEYS = ['JEV_API_KEY', 'ANTHROPIC_API_KEY', 'OPENAI_API_KEY'];

function dropModelKeys(): void {
  for (const key of MODEL_KEYS) delete process.env[key];
}

function write(path: string, text: string): void {
  mkdirSync(resolve(path, '..'), { recursive: true });
  writeFileSync(path, text);
}

// One suite's VS Code: the tool it tests, the test file it loads (`scry-download` loads
// download.test.js) and the tool's binary, which the user settings name (`<tool>.path` is read
// from user settings only); none when the extension is to find or download it itself.
interface Launch {
  tool: Tool;
  testFile: string;
  binary?: string;
}

// userSettings is the user's settings.json of a run: the other three tools off, and this tool's
// binary when there is one.
function userSettings(launch: Launch): string {
  const off = TOOLS.filter(tool => tool !== launch.tool).map(tool => [`sorcerer.${tool}.enabled`, 'off']);
  const path = launch.binary ? [[`${launch.tool}.path`, launch.binary]] : [];
  return JSON.stringify(Object.fromEntries([...off, ...path]));
}

// runs VS Code on a workspace with the suite's test file, in a user data directory of its own
// (so no download or answer is remembered from an earlier run), named short: VS Code puts a
// socket in it, and macOS refuses a socket path over 103 characters
async function launch(base: string, ws: string, which: Launch, env: Record<string, string>): Promise<void> {
  write(join(base, 'ud', 'User', 'settings.json'), userSettings(which));
  await runTests({
    version: process.env.VSCODE_VERSION ?? 'stable',
    extensionDevelopmentPath: ROOT,
    extensionTestsPath: join(__dirname, 'index.js'),
    launchArgs: [ws, '--disable-extensions', '--disable-workspace-trust', '--skip-welcome', '--skip-release-notes',
      '--force-disable-user-env', `--user-data-dir=${join(base, 'ud')}`],
    extensionTestsEnv: { SORCERER_E2E_TEST_FILE: which.testFile, ...env },
  });
}

// the settings every run's workspace has: no trust prompt, no local history
function workspaceSettings(ws: string): void {
  write(join(ws, '.vscode', 'settings.json'), JSON.stringify({
    'security.workspace.trust.enabled': false,
    'workbench.localHistory.enabled': false,
  }, null, 2));
}

function git(ws: string, ...args: string[]): void {
  execFileSync('git', ['-c', 'user.name=e2e', '-c', 'user.email=e2e@example.com', '-c', 'core.autocrlf=false', ...args], { cwd: ws });
}

// the binary a suite runs: the variable's, else the workspace's target/debug build; a missing
// one is said with the command that builds it
function binaryFor(variable: string, name: string, built: string): string {
  const path = process.env[variable] ?? join(TARGET, `${name}${EXE}`);
  if (!existsSync(path)) throw new Error(`no ${name} at ${path}: run ${built}, or set ${variable}`);
  return path;
}

// userDirs is the user's config and cache directories (the trust list, the grammar cache) as
// the run's own, made.
function userDirs(home: string): Record<string, string> {
  const dirs: Record<string, string> = process.platform === 'win32'
    ? { APPDATA: join(home, 'AppData', 'Roaming'), LOCALAPPDATA: join(home, 'AppData', 'Local') }
    : { XDG_CONFIG_HOME: join(home, '.config'), XDG_CACHE_HOME: join(home, '.cache') };
  for (const dir of Object.values(dirs)) mkdirSync(dir, { recursive: true });
  return dirs;
}

// A project (a folder with .git) holding a.py, served by the fake `scry lsp`, which answers
// every save with one bug on line 2 of the file (the finding in replies/diagnostics.json).
async function scrySuite(base: string): Promise<void> {
  const ws = join(base, 'ws');
  const replies = join(base, 'replies');
  mkdirSync(join(ws, '.git'), { recursive: true });
  write(join(ws, 'a.py'), 'def f(x):\n    return x + 2\n');
  write(join(replies, 'diagnostics.json'), JSON.stringify([
    { line: 1, code: 'bug', statement: 'f adds two, not one. The caller expects one.', rule: 'r1', id: 'f1' },
  ]));
  workspaceSettings(ws);
  await launch(base, ws, { tool: 'scry', testFile: 'scry', binary: join(ROOT, 'test/fake-lsp/fake-lsp') },
    { SCRY_E2E_WS: ws, FAKE_LSP_LOG: join(base, 'fake.log'), FAKE_LSP_REPLIES: replies });
}

// A git project with a.py committed, no scry anywhere the extension looks, no model, and this
// extension's version of scry (SCRY_E2E_BINARY, else the workspace's target/debug build)
// packed as the release packs it and served from 127.0.0.1 through SCRY_RELEASES_URL.
async function scryDownloadSuite(base: string): Promise<void> {
  const own = ownScry();
  if (own && !process.env.CI) {
    console.log(`the download suite is skipped: the extension would find your own ${own} (CI runs it)`);
    return;
  }
  if (own) throw new Error(`the download suite needs a machine with no scry, and ${own} exists`);
  const version = String(JSON.parse(readFileSync(join(ROOT, 'package.json'), 'utf8')).version);
  const ws = join(base, 'ws');
  write(join(ws, 'a.py'), 'def total(prices):\n    return sum(prices)\n');
  git(ws, 'init', '-q');
  git(ws, 'add', '.');
  git(ws, 'commit', '-q', '-m', 'start');
  // a workspace's scry.path is ignored: were it read, the extension would run node and never
  // offer the download
  write(join(ws, '.vscode/settings.json'), JSON.stringify({
    'scry.path': process.execPath,
    'security.workspace.trust.enabled': false,
    'workbench.localHistory.enabled': false,
  }, null, 2));
  const server = await serveDirectory(packRelease(join(base, 'release'), version));
  try {
    await launch(base, ws, { tool: 'scry', testFile: 'download' }, {
      SCRY_E2E_WS: ws,
      SCRY_RELEASES_URL: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
      SCRY_E2E_BINARY_AT: join(base, 'ud', 'User', 'globalStorage', 'sorcererdev.sorcerer', 'bin', version, SCRY_EXE),
      ...withoutModel(),
    });
  } finally {
    server.close();
  }
}

// conjure's suite: VS Code on a small project, with the real `conjure lsp` and a fake `claude`
// that answers every call with one canned change (see conjure.test.ts).
async function conjureSuite(base: string): Promise<void> {
  const conjure = binaryFor('CONJURE_E2E_BINARY', 'conjure', 'cargo build -p sorcerer-conjure');
  const fake = binaryFor('CONJURE_E2E_FAKE_CLAUDE', 'fake-claude', 'cargo build -p sorcerer-models --bin fake-claude');
  const ws = join(base, 'ws');
  write(join(ws, 'a.py'), 'def f(x):\n    pass\n');
  workspaceSettings(ws);
  git(ws, 'init', '-q');
  git(ws, 'add', '.');
  git(ws, 'commit', '-q', '-m', 'start');
  // conjure picks the `claude` provider when a `claude` is on PATH: the fake, copied there. The
  // project's own config also runs the fake as the provider's runner, because VS Code on macOS
  // may put another PATH (the login shell's, with the real `claude`) before ours; a runner is why
  // the project must be trusted: `conjure trust`, below
  const bin = join(base, 'bin');
  mkdirSync(bin);
  copyFileSync(fake, join(bin, `claude${EXE}`));
  write(join(ws, '.sorcerer/config.toml'), `[model.providers.claude]\nrunner = '${fake}'\n`);
  const dirs = userDirs(join(base, 'home'));
  execFileSync(conjure, ['trust'], { cwd: ws, env: { ...process.env, ...dirs } });
  await launch(base, ws, { tool: 'conjure', testFile: 'conjure', binary: conjure }, {
    CONJURE_E2E_WS: ws,
    FAKE_CLAUDE_REPLY: conjureReply(),
    PATH: `${bin}${delimiter}${process.env.PATH ?? ''}`,
    ...dirs,
  });
}

// The reply the fake claude gives conjure: a goal, the changed file and a new test file.
function conjureReply(): string {
  const text = '<goal>fill f</goal>'
    + '<file path="a.py">def f(x):\n    return x + 1\n</file>'
    + '<file path="a__test.py">from a import f\n\n\ndef test_f():\n    assert f(1) == 2\n</file>';
  return JSON.stringify({ result: text, total_cost_usd: 0.001, duration_ms: 1000, is_error: false, usage: { input_tokens: 3, output_tokens: 4 } });
}

// spellbook's suite: VS Code on spellbook's bistro corpus (conjure's bistro base with the
// corpus's generators and rules as .sorcerer/spellbook/, and the planted sqlite3 import), with
// the real `spellbook lsp`. No model is called: spellbook calls none.
async function spellbookSuite(base: string): Promise<void> {
  const spellbook = binaryFor('SPELLBOOK_E2E_BINARY', 'spellbook', 'cargo build -p sorcerer-spellbook');
  const ws = join(base, 'ws');
  makeBistro(ws);
  const dirs = userDirs(join(base, 'home'));
  warmUp(spellbook, ws, dirs);
  // the corpus's commands/__init__.py with its region markers, for the sync-on-save case
  await launch(base, ws, { tool: 'spellbook', testFile: 'spellbook', binary: spellbook },
    { SPELLBOOK_E2E_WS: ws, SPELLBOOK_E2E_REGION_FILE: REGION_FILE, ...dirs });
}

// makeBistro copies the corpus into WS as one commit, then plants the check case (a command
// that imports sqlite3) as a second.
function makeBistro(ws: string): void {
  cpSync(join(REPO, 'corpus', 'conjure', 'bistro', 'base'), ws, { recursive: true });
  cpSync(join(REPO, 'corpus', 'spellbook', 'bistro', 'spellbook'), join(ws, '.sorcerer', 'spellbook'), { recursive: true });
  workspaceSettings(ws);
  git(ws, 'init', '-q');
  git(ws, 'add', '.');
  git(ws, 'commit', '-q', '-m', 'start');
  git(ws, 'apply', join(REPO, 'corpus', 'spellbook', 'bistro', 'cases', 'check', 'sqlite3-in-command.patch'));
  git(ws, 'commit', '-q', '-a', '-m', 'a command imports sqlite3');
}

// warmUp trusts the project (harmless when nothing needs it) and runs the rules once before
// VS Code starts: the grammar is built into the run's cache, and the planted case is proved
// (exit 1, an error finding) before the editor is involved.
function warmUp(spellbook: string, ws: string, dirs: Record<string, string>): void {
  const env = { ...process.env, ...dirs };
  execFileSync(spellbook, ['trust'], { cwd: ws, env });
  const check = spawnSync(spellbook, ['check', '--json'], { cwd: ws, env, encoding: 'utf8' });
  if (check.status !== 1) {
    throw new Error(`spellbook check should find the planted sqlite3 import (exit 1), got ${check.status}\n${check.stdout}\n${check.stderr}`);
  }
}

// lackey's suite: VS Code on a small project, with the real `lackey lsp` and the fake `claude`
// its harness tests run (`lackey-fake-claude`), which plays the script the test writes to
// LACKEY_E2E_SCRIPT and really calls lackey's tools and hooks (see lackey.test.ts).
async function lackeySuite(base: string): Promise<void> {
  const lackey = binaryFor('LACKEY_E2E_BINARY', 'lackey', 'cargo build -p sorcerer-lackey --features fake-claude');
  const fake = binaryFor('LACKEY_E2E_FAKE_CLAUDE', 'lackey-fake-claude', 'cargo build -p sorcerer-lackey --features fake-claude');
  const ws = join(base, 'ws');
  write(join(ws, 'cart.py'), 'def total(cart):\n    return 1\n');
  workspaceSettings(ws);
  git(ws, 'init', '-q');
  git(ws, 'add', '.');
  git(ws, 'commit', '-q', '-m', 'start');
  // the project's config runs the fake as `claude` (a runner is why the project must be
  // trusted: `lackey trust`, below); no JEV_API_KEY, so only an empty body is offered
  write(join(ws, '.sorcerer/config.toml'), `[model.providers.claude]\nrunner = '${fake}'\n`);
  const dirs = userDirs(join(base, 'home'));
  execFileSync(lackey, ['trust'], { cwd: ws, env: { ...process.env, ...dirs } });
  await launch(base, ws, { tool: 'lackey', testFile: 'lackey', binary: lackey }, {
    LACKEY_E2E_WS: ws,
    LACKEY_E2E_SCRIPT: join(base, 'script.json'),
    FAKE_LACKEY_SCRIPT: join(base, 'script.json'),
    FAKE_LACKEY_LOG: join(base, 'fake.jsonl'),
    ...dirs,
  });
}

// packRelease lays out <dir>/v<version>/<asset> and <asset>.sha256 as cargo-dist does
// (checked against v0.1.0-rc.1): a .zip holds the files at its top, a .tar.gz holds one
// directory named for the archive; the sum is `<sum> *<asset>`.
function packRelease(dir: string, version: string): string {
  const binary = process.env.SCRY_E2E_BINARY ?? join(TARGET, SCRY_EXE);
  if (!existsSync(binary)) throw new Error(`no scry at ${binary}: run cargo build -p sorcerer-scry, or set SCRY_E2E_BINARY`);
  const target = targetFor(process.platform, process.arch);
  if (!target) throw new Error(`the release has no target for ${process.platform} ${process.arch}`);
  const asset = assetFor('scry', target);
  const stem = asset.replace(/\.(zip|tar\.gz)$/, '');
  const stage = join(dir, 'stage');
  const top = asset.endsWith('.zip') ? stage : join(stage, stem);
  mkdirSync(top, { recursive: true });
  writeFileSync(join(top, SCRY_EXE), readFileSync(binary), { mode: 0o755 });
  writeFileSync(join(top, 'README.md'), 'scry\n');
  const out = join(dir, `v${version}`);
  mkdirSync(out, { recursive: true });
  // -a picks the format from the name: .zip or .tar.gz
  execFileSync(tarProgram(), ['-a', '-cf', join(out, asset), '-C', stage, ...readdirSync(stage)]);
  const sum = createHash('sha256').update(readFileSync(join(out, asset))).digest('hex');
  writeFileSync(join(out, `${asset}.sha256`), `${sum} *${asset}\n`);
  return dir;
}

// serveDirectory serves a directory's files over http on a free local port
async function serveDirectory(dir: string): Promise<Server> {
  const server = createServer((req, res) => {
    const file = join(dir, decodeURIComponent((req.url ?? '/').split('?')[0]));
    if (!file.startsWith(dir) || !existsSync(file)) {
      res.writeHead(404).end();
      return;
    }
    const body = readFileSync(file);
    res.writeHead(200, { 'content-length': body.length }).end(body);
  });
  await new Promise<void>(res => server.listen(0, '127.0.0.1', res));
  return server;
}

// withoutModel: no model can be called (the keys emptied, which scry reads as unset; without
// Jev scry does not review) and, on Unix, a PATH without a directory holding scry or claude.
// The Windows runner has neither, and its PATH is left alone.
function withoutModel(): Record<string, string> {
  const keys = { JEV_API_KEY: '', ANTHROPIC_API_KEY: '' };
  if (process.platform === 'win32') return keys;
  const path = (process.env.PATH ?? '').split(delimiter)
    .filter(dir => !existsSync(join(dir, SCRY_EXE)) && !existsSync(join(dir, 'claude')))
    .join(delimiter);
  return { ...keys, PATH: path };
}

// ownScry is a scry in the home directories the extension looks in. VS Code hangs with a home
// of its own, so a developer who has one cannot run the download suite; CI never has one.
function ownScry(): string | undefined {
  return [join(homedir(), '.cargo', 'bin', SCRY_EXE), join(homedir(), '.local', 'bin', SCRY_EXE)].find(p => existsSync(p));
}

main().catch(err => {
  console.error(err);
  process.exit(1);
});
