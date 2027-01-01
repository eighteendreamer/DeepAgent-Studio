import { catalog, type Engine } from "./catalog";

export interface Connection {
  id: string;
  name: string;
  engine: Engine;
  host: string;
  port: number;
  database: string;
  username: string;
  options: Record<string, string>;
  previewDatabases?: string[];
  opened: boolean;
}

export const isFile = (engine: Engine) => ["sqlite", "duckdb", "access"].includes(engine);
export const isJdbc = (engine: Engine) => catalog[engine].driver === "jdbc" && catalog[engine].port === 0;
export const isRedis = (engine: Engine) => engine === "redis" || engine === "valkey";
export const isSql = (engine: Engine) => ["sql", "analytics", "domestic", "lightweight", "jdbc"].includes(catalog[engine].category);

export function createConnection(engine: Engine): Connection {
  const { name, port, user } = catalog[engine];
  return {
    id: crypto.randomUUID(), name, engine, port, username: user, opened: false,
    host: isFile(engine) || isJdbc(engine) ? "" : "127.0.0.1",
    database: isRedis(engine) ? "0" : "",
    options: { auth: "password", sshPort: "22", sshUser: "root", route: "direct", proxyPort: "8080",
      timeout: "10", readTimeout: "30", encoding: "UTF-8", tlsMode: "require", fileMode: "existing" },
  };
}

const aliases: Record<string, Engine> = { postgresql: "postgres", mssql: "sqlserver", mongo: "mongodb" };

export function parseConnectionUri(text: string, engine: Engine): Connection | null {
  try {
    const raw = text.trim();
    if (isJdbc(engine)) return /^jdbc:[\w-]+:.+/i.test(raw) ? { ...createConnection(engine), host: raw } : null;
    if (isFile(engine)) {
      const host = decodeURIComponent(raw.replace(/^(sqlite|duckdb|file):(?:\/\/)?/i, "").replace(/^\/([A-Za-z]:)/, "$1"));
      return host ? { ...createConnection(engine), host } : null;
    }
    const url = new URL(raw.replace(/^jdbc:/i, ""));
    const scheme = url.protocol.slice(0, -1);
    const driver = Object.prototype.hasOwnProperty.call(aliases, scheme) ? aliases[scheme] : scheme;
    if (!url.hostname || !(driver === catalog[engine].driver || driver === engine ||
        ["http", "https"].includes(driver) || (engine === "valkey" && driver === "redis"))) return null;
    const result = createConnection(engine);
    result.host = decodeURIComponent(url.hostname);
    result.port = url.port ? Number(url.port) : result.port;
    result.username = decodeURIComponent(url.username) || result.username;
    result.options.password = decodeURIComponent(url.password);
    result.database = decodeURIComponent(url.pathname.slice(1)) || result.database;
    return result;
  } catch { return null; }
}

const validPort = (value: number | string) => Number.isInteger(+value) && +value > 0 && +value <= 65535;
export function validate(draft: Connection, connections: Connection[]): [string, string] | null {
  const { engine, name, host, port, options: o } = draft;
  if (!name.trim() || !host.trim()) return ["general", "missing"];
  if (connections.some(c => c.id !== draft.id && c.name.toLowerCase() === name.trim().toLowerCase())) return ["general", "duplicate"];
  if (catalog[engine].port && (!validPort(port) || /[\s/?#@]/.test(host.trim()))) return ["general", "invalidHost"];
  if (isJdbc(engine) && !/^jdbc:[\w-]+:.+/i.test(host.trim())) return ["general", "invalidUri"];
  if (isRedis(engine) && (!/^\d+$/.test(draft.database) || Number(draft.database) > 255)) return ["general", "invalidRedis"];
  if (o.tls && !!o.cert !== !!o.certKey) return ["ssl", "certPair"];
  if (o.route === "ssh" && (!o.sshHost?.trim() || !o.sshUser.trim() || !validPort(o.sshPort))) return ["transport", "invalidSsh"];
  if (o.route === "ssh" && o.auth === "key" && !o.key?.trim()) return ["transport", "missingKey"];
  if (["HTTP", "SOCKS5"].includes(o.route) &&
    (!o.proxyHost?.trim() || /[\s/?#@]/.test(o.proxyHost) || !validPort(o.proxyPort) || (o.proxyPassword && !o.proxyUser?.trim()))) {
    return ["transport", "invalidProxy"];
  }
  if (![o.timeout, o.readTimeout].every(validPort)) return ["advanced", "invalidTimeout"];
  return null;
}

export function address(c: Connection) {
  if (isJdbc(c.engine)) return c.host.split(/[?;]/)[0].replace(/(\/\/).*@/, "$1");
  return c.port ? c.host + ":" + c.port : c.host;
}

export function forWindow(draft: Connection): Connection {
  const options = { ...draft.options };
  if (!options.remember) {
    for (const key of ["password", "sshPassword", "passphrase", "proxyPassword"]) delete options[key];
  }
  return { ...draft, name: draft.name.trim(), host: draft.host.trim(), database: draft.database.trim(), options };
}
