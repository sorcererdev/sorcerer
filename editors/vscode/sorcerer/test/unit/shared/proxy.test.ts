import * as assert from 'node:assert/strict';
import { test } from 'node:test';
import { proxyFor, proxySourcesOf, type ProxySources } from '../../../src/shared/proxy';

const GITHUB = 'https://github.com/sorcererdev/sorcerer/releases/download/v0.1.0/x.tar.gz';

function sources(proxySetting: string, env: NodeJS.ProcessEnv, strictSSL = true): ProxySources {
  return { proxySetting, strictSSL, env };
}

test('nothing_set_goes_direct', () => {
  assert.equal(proxyFor(GITHUB, sources('', {})), undefined);
});

test('the_http_proxy_setting_wins_over_the_environment', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('http://setting:8080', { HTTPS_PROXY: 'http://env:3128' })),
    { url: 'http://setting:8080', strictSSL: true });
});

test('an_https_address_takes_HTTPS_PROXY_then_ALL_PROXY_never_HTTP_PROXY', () => {
  assert.equal(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://s:1', ALL_PROXY: 'http://a:3' }))?.url, 'http://s:1');
  assert.equal(proxyFor(GITHUB, sources('', { HTTP_PROXY: 'http://p:2', ALL_PROXY: 'http://a:3' }))?.url, 'http://a:3');
  assert.equal(proxyFor(GITHUB, sources('', { HTTP_PROXY: 'http://p:2' })), undefined);
});

test('an_http_address_takes_HTTP_PROXY_then_ALL_PROXY', () => {
  assert.equal(proxyFor('http://mirror.example/x', sources('', { HTTPS_PROXY: 'http://s:1' })), undefined);
  assert.equal(proxyFor('http://mirror.example/x', sources('', { HTTP_PROXY: 'http://p:2', ALL_PROXY: 'http://a:3' }))?.url, 'http://p:2');
  assert.equal(proxyFor('http://mirror.example/x', sources('', { all_proxy: 'http://a:3' }))?.url, 'http://a:3');
});

test('upper_case_names_come_first', () => {
  assert.equal(proxyFor(GITHUB, sources('', { https_proxy: 'http://lower:1', HTTPS_PROXY: 'http://upper:2' }))?.url, 'http://upper:2');
  assert.equal(proxyFor(GITHUB, sources('', { https_proxy: 'http://lower:1' }))?.url, 'http://lower:1');
});

test('NO_PROXY_sends_a_named_host_direct_even_with_the_setting', () => {
  const env = { HTTPS_PROXY: 'http://env:3128', no_proxy: 'localhost, .corp github.com' };
  assert.equal(proxyFor(GITHUB, sources('', env)), undefined);
  assert.equal(proxyFor(GITHUB, sources('http://setting:8080', env)), undefined);
  assert.equal(proxyFor('https://mirror.corp/x', sources('', env)), undefined);
  assert.equal(proxyFor('https://objects.githubusercontent.com/x', sources('', env))?.url, 'http://env:3128');
  assert.equal(proxyFor('https://notgithub.com/x', sources('', env))?.url, 'http://env:3128');
});

test('NO_PROXY_star_and_ports', () => {
  assert.equal(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://p:1', no_proxy: '*' })), undefined);
  const env = { HTTP_PROXY: 'http://p:1', NO_PROXY: 'localhost:8080,[::1]:9000,::2' };
  assert.equal(proxyFor('http://localhost:8080/x', sources('', env)), undefined);
  assert.equal(proxyFor('http://localhost:9000/x', sources('', env))?.url, 'http://p:1');
  assert.equal(proxyFor('http://[::1]:9000/x', sources('', env)), undefined);
  assert.equal(proxyFor('http://[::2]:1234/x', sources('', env)), undefined);
  assert.equal(proxyFor('https://github.com:443/x', sources('', { HTTPS_PROXY: 'http://p:1', NO_PROXY: 'github.com:443' })), undefined);
});

test('strict_ssl_off_is_carried_to_the_chosen_proxy', () => {
  assert.deepEqual(proxyFor(GITHUB, sources('', { HTTPS_PROXY: 'http://p:1' }, false)), { url: 'http://p:1', strictSSL: false });
});

test('the_sources_are_read_from_vscode_http_settings', () => {
  const settings: Record<string, unknown> = { proxy: ' http://setting:8080 ', proxyStrictSSL: false };
  const http = { get: <T>(key: string) => settings[key] as T | undefined };
  assert.deepEqual(proxySourcesOf(http, { A: 'b' }), { proxySetting: 'http://setting:8080', strictSSL: false, env: { A: 'b' } });
  assert.deepEqual(proxySourcesOf({ get: () => undefined }, {}), { proxySetting: '', strictSSL: true, env: {} });
});
