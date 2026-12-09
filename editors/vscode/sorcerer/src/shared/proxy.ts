// Which proxy, if any, a download goes through. Nothing here touches the network: download.ts
// asks proxyFor for each address it fetches and sends the request the way it says.

// Who sends a download through a proxy:
// - 'vscode': VS Code 1.96 and later proxy the global `fetch` themselves (`http.fetchAdditionalSupport`,
//   on by default), with all VS Code knows: `http.proxy`, the environment, the system's settings
//   and PAC files, `http.noProxy`, proxy logins and the system's certificates. The download leaves
//   it to them;
// - 'extension': VS Code 1.91 to 1.95, or `http.fetchAdditionalSupport` turned off: the global
//   `fetch` reads no proxy, so the extension chooses one (proxyFor) and sends through it;
// - 'off': `http.proxySupport` is `off`: no proxy, as the user asked.
export type FetchProxying = 'vscode' | 'extension' | 'off';

// Whether the certificates of the proxy and of the server behind it are checked. Only
// `http.proxyStrictSSL: false` makes them unchecked.
export type Certificates = 'checked' | 'unchecked';

// What a proxy is chosen from: who proxies (FetchProxying), VS Code's settings `http.proxy`,
// `http.proxyStrictSSL` and `http.noProxy`, and the environment VS Code was started in
// (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`, in upper or lower case).
export interface ProxySources {
  proxying: FetchProxying;
  proxySetting: string;
  certificates: Certificates;
  noProxySetting: string[];
  env: NodeJS.ProcessEnv;
}

// How a request is sent:
// - 'global': with the global `fetch` (VS Code's proxying where it does it, else direct);
// - 'through': through the proxy at `url` (credentials included when there are any, as in
//   `http://user:password@proxy.example:8080`);
// - 'unsupported': a proxy is set whose kind the extension cannot use (`socks5://…`): the request
//   goes as 'global' does, and download.ts says so in the log.
export type ProxyChoice =
  | { route: 'global' }
  | { route: 'through'; url: string; certificates: Certificates }
  | { route: 'unsupported'; url: string };

// The part of VS Code's configuration the proxy settings are read through:
// `vscode.workspace.getConfiguration('http')` is one; the unit tests pass a stand-in.
export interface HttpSettings {
  get<T>(key: string): T | undefined;
}

// proxySourcesOf gathers what proxyFor chooses from; `vscodeVersion` is `vscode.version`. The
// `http.*` settings are application settings, so a workspace cannot point the download at a
// proxy of its own.
//
// Example: on VS Code 1.95.3 with `http.proxy` set to `proxy.corp:3128`, `proxying` is
// 'extension' and `proxySetting` is `proxy.corp:3128`; on 1.96.0 `proxying` is 'vscode'.
export function proxySourcesOf(http: HttpSettings, env: NodeJS.ProcessEnv, vscodeVersion: string): ProxySources {
  return {
    proxying: fetchProxyingOf(http, vscodeVersion),
    proxySetting: (http.get<string>('proxy') ?? '').trim(),
    certificates: http.get<boolean>('proxyStrictSSL') === false ? 'unchecked' : 'checked',
    noProxySetting: http.get<string[]>('noProxy') ?? [],
    env,
  };
}

// fetchProxyingOf says who proxies the global `fetch` in this VS Code (see FetchProxying).
function fetchProxyingOf(http: HttpSettings, vscodeVersion: string): FetchProxying {
  if (http.get<string>('proxySupport') === 'off') return 'off';
  const [major, minor] = vscodeVersion.split('.').map(Number);
  const patchesFetch = major > 1 || (major === 1 && minor >= 96);
  return patchesFetch && http.get<boolean>('fetchAdditionalSupport') !== false ? 'vscode' : 'extension';
}

// proxyFor is how a request to `address` is sent. Unless the extension does the proxying
// ('extension'), it is 'global'. Otherwise:
// 1. a host that `NO_PROXY` or `http.noProxy` names goes 'global' (direct), whatever else is set;
// 2. otherwise VS Code's `http.proxy`, when it is set;
// 3. otherwise the environment's: `HTTPS_PROXY` for an https address, `HTTP_PROXY` for an http
//    one, else `ALL_PROXY` for either (as curl and the tools' own grammar download read them:
//    `HTTP_PROXY` is not used for an https address).
// A proxy written without a scheme (`proxy.corp:3128`) is taken as `http://`, as curl does; one
// that is neither http nor https is 'unsupported'.
//
// Example: with `HTTPS_PROXY=proxy.corp:3128` and `NO_PROXY=localhost,.corp`,
// `https://github.com/…` goes through `http://proxy.corp:3128`, and `https://mirror.corp/…`
// goes direct.
export function proxyFor(address: string, sources: ProxySources): ProxyChoice {
  if (sources.proxying !== 'extension') return { route: 'global' };
  const target = new URL(address);
  const noProxy = [variable(sources.env, 'no_proxy') ?? '', ...sources.noProxySetting].join(',');
  if (bypassed(target, noProxy)) return { route: 'global' };
  const written = sources.proxySetting || environmentProxy(target, sources.env);
  if (!written) return { route: 'global' };
  const url = /^[a-z][a-z0-9+.-]*:\/\//i.test(written) ? written : `http://${written}`;
  if (!/^https?:\/\//i.test(url)) return { route: 'unsupported', url };
  return { route: 'through', url, certificates: sources.certificates };
}

// environmentProxy is the environment's proxy for the address's scheme, or undefined.
function environmentProxy(target: URL, env: NodeJS.ProcessEnv): string | undefined {
  const forScheme = variable(env, target.protocol === 'https:' ? 'https_proxy' : 'http_proxy');
  return forScheme || variable(env, 'all_proxy') || undefined;
}

// variable reads an environment variable by its upper-case name, then its lower-case one; an
// empty value counts as not set, so an empty `HTTPS_PROXY` does not hide `https_proxy`.
function variable(env: NodeJS.ProcessEnv, name: string): string | undefined {
  return env[name.toUpperCase()]?.trim() || env[name]?.trim() || undefined;
}

// bypassed says whether a no-proxy list (entries separated by commas or spaces) names the
// target: `*` names every host; `example.com` and `.example.com` name it and every host under
// it; an entry with a port (`localhost:8080`) names that port only. Address ranges
// (`10.0.0.0/8`) are not understood.
//
// Example: `.corp,localhost:8080` names `mirror.corp` and `localhost:8080`, not `localhost:9000`.
function bypassed(target: URL, noProxy: string): boolean {
  const port = target.port || (target.protocol === 'https:' ? '443' : '80');
  const host = target.hostname.toLowerCase().replace(/^\[|\]$/g, '');
  return noProxy
    .split(/[\s,]+/)
    .filter((entry) => entry !== '')
    .some((entry) => entry === '*' || namesHost(entry.toLowerCase(), host, port));
}

// namesHost says whether one no-proxy entry names this host and port.
function namesHost(entry: string, host: string, port: string): boolean {
  const named = hostAndPort(entry);
  if (named.port && named.port !== port) return false;
  const domain = named.host.replace(/^\*?\./, '');
  return host === domain || host.endsWith(`.${domain}`);
}

// hostAndPort splits a no-proxy entry: `[::1]:8080` and `localhost:8080` have a port; `::1`,
// an IPv6 address without brackets, has none.
function hostAndPort(entry: string): { host: string; port?: string } {
  const bracketed = /^\[(.*)\](?::(\d+))?$/.exec(entry);
  if (bracketed) return { host: bracketed[1], port: bracketed[2] };
  const withPort = /^([^:]*):(\d+)$/.exec(entry);
  return withPort ? { host: withPort[1], port: withPort[2] } : { host: entry };
}
