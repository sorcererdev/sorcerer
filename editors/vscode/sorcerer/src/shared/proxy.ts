// Which proxy, if any, a download goes through. Nothing here touches the network: download.ts
// asks proxyFor for each address it fetches and sends the request through what it says.

// What a proxy is chosen from: VS Code's own settings, `http.proxy` and `http.proxyStrictSSL`,
// and the environment VS Code was started in (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`,
// `NO_PROXY`, in upper or lower case).
export interface ProxySources {
  proxySetting: string;
  strictSSL: boolean;
  env: NodeJS.ProcessEnv;
}

// The proxy a request goes through: its address (`http://user:password@proxy.example:8080`,
// credentials included when there are any) and whether the certificates of the proxy and of the
// server behind it are checked.
export interface ChosenProxy {
  url: string;
  strictSSL: boolean;
}

// The part of VS Code's configuration the proxy settings are read through:
// `vscode.workspace.getConfiguration('http')` is one; the unit tests pass a stand-in.
export interface HttpSettings {
  get<T>(key: string): T | undefined;
}

// proxySourcesOf gathers what proxyFor chooses from. `http.proxy` is an application setting,
// so a workspace's settings cannot point the download at a proxy of its own.
export function proxySourcesOf(http: HttpSettings, env: NodeJS.ProcessEnv): ProxySources {
  return { proxySetting: (http.get<string>('proxy') ?? '').trim(), strictSSL: http.get<boolean>('proxyStrictSSL') ?? true, env };
}

// proxyFor is the proxy a request to `address` goes through, or undefined to go direct:
// 1. a host that `NO_PROXY` names goes direct, whatever else is set;
// 2. otherwise VS Code's `http.proxy`, when it is set;
// 3. otherwise the environment's: `HTTPS_PROXY` for an https address, `HTTP_PROXY` for an http
//    one, else `ALL_PROXY` for either. These are the rules the tools' own grammar download
//    follows (reqwest's), and curl's: `HTTP_PROXY` is not used for an https address.
// `http.proxyStrictSSL` (true unless set false) says whether certificates are checked, whichever
// proxy was chosen.
//
// Example: with `HTTPS_PROXY=http://proxy.corp:3128` and `NO_PROXY=localhost,.corp`,
// `https://github.com/…` goes through `http://proxy.corp:3128`, and `https://mirror.corp/…`
// goes direct.
export function proxyFor(address: string, sources: ProxySources): ChosenProxy | undefined {
  const target = new URL(address);
  if (bypassed(target, variable(sources.env, 'no_proxy') ?? '')) return undefined;
  const url = sources.proxySetting || environmentProxy(target, sources.env);
  return url ? { url, strictSSL: sources.strictSSL } : undefined;
}

// environmentProxy is the environment's proxy for the address's scheme, or undefined.
function environmentProxy(target: URL, env: NodeJS.ProcessEnv): string | undefined {
  const forScheme = variable(env, target.protocol === 'https:' ? 'https_proxy' : 'http_proxy');
  return forScheme || variable(env, 'all_proxy') || undefined;
}

// variable reads an environment variable by its upper-case name, then its lower-case one, as
// the tools' grammar download (reqwest) does.
function variable(env: NodeJS.ProcessEnv, name: string): string | undefined {
  return (env[name.toUpperCase()] ?? env[name])?.trim();
}

// bypassed says whether `NO_PROXY` (entries separated by commas or spaces) names the target:
// `*` names every host; `example.com` and `.example.com` name it and every host under it; an
// entry with a port (`localhost:8080`) names that port only.
//
// Example: `NO_PROXY=.corp,localhost:8080` names `mirror.corp` and `localhost:8080`, not
// `localhost:9000`.
function bypassed(target: URL, noProxy: string): boolean {
  const port = target.port || (target.protocol === 'https:' ? '443' : '80');
  const host = target.hostname.toLowerCase().replace(/^\[|\]$/g, '');
  return noProxy
    .split(/[\s,]+/)
    .filter((entry) => entry !== '')
    .some((entry) => entry === '*' || namesHost(entry.toLowerCase(), host, port));
}

// namesHost says whether one `NO_PROXY` entry names this host and port.
function namesHost(entry: string, host: string, port: string): boolean {
  const named = hostAndPort(entry);
  if (named.port && named.port !== port) return false;
  const domain = named.host.replace(/^\*?\./, '');
  return host === domain || host.endsWith(`.${domain}`);
}

// hostAndPort splits a `NO_PROXY` entry: `[::1]:8080` and `localhost:8080` have a port; `::1`,
// an IPv6 address without brackets, has none.
function hostAndPort(entry: string): { host: string; port?: string } {
  const bracketed = /^\[(.*)\](?::(\d+))?$/.exec(entry);
  if (bracketed) return { host: bracketed[1], port: bracketed[2] };
  const withPort = /^([^:]*):(\d+)$/.exec(entry);
  return withPort ? { host: withPort[1], port: withPort[2] } : { host: entry };
}
