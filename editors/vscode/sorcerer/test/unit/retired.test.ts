import * as assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { test } from 'node:test';

// the tests run from out/test/unit: the extension's folder is three up, `retired/` is beside it
const EXTENSION = join(__dirname, '..', '..', '..');
const RETIRED = join(EXTENSION, '..', 'retired');
// each stub's name before it moved: the four tools' own extensions, and Sorcerer 0.17.0
// (`sorcererdev.sorcerer`), the one extension before it was renamed Sorcerer Tools
const OLD_NAMES: Record<string, string> = { scry: 'Scry', conjure: 'Conjure', spellbook: 'Spellbook', lackey: 'Lackey', sorcerer: 'Sorcerer' };

function stubs(): string[] {
  return readdirSync(RETIRED).sort();
}

function manifestOf(stub: string): Record<string, unknown> {
  return JSON.parse(readFileSync(join(RETIRED, stub, 'package.json'), 'utf8'));
}

// workspaceVersion is the `version = "…"` line of the workspace's Cargo.toml
function workspaceVersion(): string {
  const cargo = readFileSync(join(EXTENSION, '..', '..', '..', 'Cargo.toml'), 'utf8');
  const found = /^version\s*=\s*"([^"]+)"/m.exec(cargo);
  assert.ok(found, 'the workspace Cargo.toml names a version');
  return found[1];
}

test('each_stub_has_the_workspace_version_and_its_old_name', () => {
  assert.deepEqual(stubs(), Object.keys(OLD_NAMES).sort());
  for (const stub of stubs()) {
    const manifest = manifestOf(stub);
    assert.equal(manifest.version, workspaceVersion(), stub);
    assert.equal(manifest.name, stub);
    assert.equal(manifest.publisher, 'sorcererdev');
    assert.equal(manifest.displayName, `${OLD_NAMES[stub]} (moved to Sorcerer Tools)`);
  }
});

// a stub runs nothing and adds nothing: no code (neither `main` nor `browser`), no activation
// and no commands, keys or settings of its own, which would clash with sorcererdev.sorcerer-tools'
test('each_stub_has_no_code_no_activation_and_no_contributions', () => {
  for (const stub of stubs()) {
    const manifest = manifestOf(stub);
    assert.equal(manifest.main, undefined, stub);
    assert.equal(manifest.browser, undefined, stub);
    assert.equal(manifest.activationEvents, undefined, stub);
    assert.equal(manifest.contributes, undefined, stub);
  }
});

// a dependency, not a pack: VS Code uninstalls a pack's members with the pack, so uninstalling a
// stub that packed Sorcerer Tools would take Sorcerer Tools away too; it never uninstalls a dependency
test('each_stub_depends_on_sorcererdev_sorcerer_tools', () => {
  for (const stub of stubs()) {
    const manifest = manifestOf(stub);
    assert.deepEqual(manifest.extensionDependencies, ['sorcererdev.sorcerer-tools'], stub);
    assert.equal(manifest.extensionPack, undefined, stub);
  }
});

test('each_stub_readme_says_to_install_sorcererdev_sorcerer_tools', () => {
  for (const stub of stubs()) {
    const readme = readFileSync(join(RETIRED, stub, 'README.md'), 'utf8');
    assert.match(readme, /sorcererdev\.sorcerer-tools/, stub);
    assert.match(readme, /uninstall/i, stub);
  }
});
