import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { proxyFor, proxySourcesOf, type ProxySources } from '../../../src/shared/proxy';

const GITHUB = 'https://github.com/sorcererdev/sorcerer/releases/download/v0.1.0/x.tar.gz';

// what the extension chooses from on VS Code 1.91 to 1.95, where it does the proxying itself
function sources(proxySetting: string, env: NodeJS.ProcessEnv, more: Partial<ProxySources> = {}): ProxySources {
  return { proxying: 'extension', proxySetting, certificates: 'checked', noProxySetting: [], env, ...more };
}

function settings(values: Record<string, unknown>) {
  return { get: <T>(key: string) => values[key] as T | undefined };
}

test('nothing_set_goes_global', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', {})), { route: 'global' });
});

test('from_vscode_1_96_vscode_proxies_fetch_itself', () => {
  const env = { HTTPS_PROXY: 'http://env:3128' };
  assert.equal(proxySourcesOf(settings({ proxy: 'http://p:1' }), env, '1.96.0').proxying, 'vscode');
  assert.equal(proxySourcesOf(settings({}), env, '1.104.2').proxying, 'vscode');
  assert.equal(proxySourcesOf(settings({}), env, '2.0.0').proxying, 'vscode');
  assert.deepEqual(proxyFor(GITHUB, sources('http://p:1', env, { proxying: 'vscode' })), { route: 'global' });
});

test('before_1_96_or_with_fetch_support_off_the_extension_proxies', () => {
  assert.equal(proxySourcesOf(settings({}), {}, '1.91.1').proxying, 'extension');
  assert.equal(proxySourcesOf(settings({}), {}, '1.95.3').proxying, 'extension');
  assert.equal(proxySourcesOf(settings({ fetchAdditionalSupport: false }), {}, '1.99.0').proxying, 'extension');
});

test('proxy_support_off_means_no_proxy', () => {
  const off = proxySourcesOf(settings({ proxySupport: 'off', proxy: 'http://p:1' }), {}, '1.91.0');
  assert.equal(off.proxying, 'off');
  assert.deepEqual(proxyFor(GITHUB, off), { route: 'global' });
});

test('the_http_proxy_setting_wins_over_the_environment', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('http://setting:8080', { HTTPS_PROXY: 'http://env:3128' })),
    { route: 'through', url: 'http://setting:8080', certificates: 'checked' });
});

test('an_https_address_takes_HTTPS_PROXY_then_ALL_PROXY_never_HTTP_PROXY', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://s:1', ALL_PROXY: 'http://a:3' })),
    { route: 'through', url: 'http://s:1', certificates: 'checked' });
  assert.equal(through(GITHUB, sources('', { HTTP_PROXY: 'http://p:2', ALL_PROXY: 'http://a:3' })), 'http://a:3');
  assert.deepEqual(proxyFor(GITHUB, sources('', { HTTP_PROXY: 'http://p:2' })), { route: 'global' });
});

test('an_http_address_takes_HTTP_PROXY_then_ALL_PROXY', () => {
  assert.deepEqual(proxyFor('http://mirror.example/x', sources('', { HTTPS_PROXY: 'http://s:1' })), { route: 'global' });
  assert.equal(through('http://mirror.example/x', sources('', { HTTP_PROXY: 'http://p:2', ALL_PROXY: 'http://a:3' })), 'http://p:2');
  assert.equal(through('http://mirror.example/x', sources('', { all_proxy: 'http://a:3' })), 'http://a:3');
});

test('upper_case_names_come_first_and_an_empty_one_is_not_set', () => {
  assert.equal(through(GITHUB, sources('', { https_proxy: 'http://lower:1', HTTPS_PROXY: 'http://upper:2' })), 'http://upper:2');
  assert.equal(through(GITHUB, sources('', { https_proxy: 'http://lower:1' })), 'http://lower:1');
  assert.equal(through(GITHUB, sources('', { HTTPS_PROXY: '', https_proxy: 'http://lower:1', ALL_PROXY: 'http://a:3' })), 'http://lower:1');
});

test('a_proxy_without_a_scheme_is_http', () => {
  assert.equal(through(GITHUB, sources('', { HTTPS_PROXY: 'proxy.corp:3128' })), 'http://proxy.corp:3128');
  assert.equal(through(GITHUB, sources('user:pw@proxy.corp:3128', {})), 'http://user:pw@proxy.corp:3128');
  assert.equal(through(GITHUB, sources('https://proxy.corp:3129', {})), 'https://proxy.corp:3129');
});

test('a_socks_proxy_is_unsupported_not_a_failure', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', { ALL_PROXY: 'socks5://p:1080' })), { route: 'unsupported', url: 'socks5://p:1080' });
});

test('NO_PROXY_and_http_noProxy_send_a_named_host_direct_even_with_the_setting', () => {
  const env = { HTTPS_PROXY: 'http://env:3128', no_proxy: 'localhost, .corp github.com' };
  assert.deepEqual(proxyFor(GITHUB, sources('', env)), { route: 'global' });
  assert.deepEqual(proxyFor(GITHUB, sources('http://setting:8080', env)), { route: 'global' });
  assert.deepEqual(proxyFor('https://mirror.corp/x', sources('', env)), { route: 'global' });
  assert.equal(through('https://objects.githubusercontent.com/x', sources('', env)), 'http://env:3128');
  assert.equal(through('https://notgithub.com/x', sources('', env)), 'http://env:3128');
  const setting = sources('http://setting:8080', {}, { noProxySetting: ['mirror.example', 'other.example'] });
  assert.deepEqual(proxyFor('https://mirror.example/x', setting), { route: 'global' });
  assert.equal(through(GITHUB, setting), 'http://setting:8080');
});

test('NO_PROXY_star_and_ports', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://p:1', no_proxy: '*' })), { route: 'global' });
  const env = { HTTP_PROXY: 'http://p:1', NO_PROXY: 'localhost:8080,[::1]:9000,::2' };
  assert.deepEqual(proxyFor('http://localhost:8080/x', sources('', env)), { route: 'global' });
  assert.equal(through('http://localhost:9000/x', sources('', env)), 'http://p:1');
  assert.deepEqual(proxyFor('http://[::1]:9000/x', sources('', env)), { route: 'global' });
  assert.deepEqual(proxyFor('http://[::2]:1234/x', sources('', env)), { route: 'global' });
  assert.deepEqual(proxyFor('https://github.com:443/x', sources('', { HTTPS_PROXY: 'http://p:1', NO_PROXY: 'github.com:443' })), { route: 'global' });
});

test('unchecked_certificates_are_carried_to_the_chosen_proxy', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://p:1' }, { certificates: 'unchecked' })),
    { route: 'through', url: 'http://p:1', certificates: 'unchecked' });
});

test('the_sources_are_read_from_vscode_http_settings', () => {
  const http = settings({ proxy: ' http://setting:8080 ', proxyStrictSSL: false, noProxy: ['mirror.example'] });
  assert.deepEqual(proxySourcesOf(http, { A: 'b' }, '1.95.0'),
    { proxying: 'extension', proxySetting: 'http://setting:8080', certificates: 'unchecked', noProxySetting: ['mirror.example'], env: { A: 'b' } });
  assert.deepEqual(proxySourcesOf(settings({}), {}, '1.91.0'),
    { proxying: 'extension', proxySetting: '', certificates: 'checked', noProxySetting: [], env: {} });
});

function through(address: string, from: ProxySources): string | undefined {
  const choice = proxyFor(address, from);
  return choice.route === 'through' ? choice.url : undefined;
}
