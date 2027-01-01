import { catalog } from "./catalog";
import { isFile, isRedis, type Connection } from "./connections";
import { tables, type PreviewTable } from "./preview";

export type ObjectKind = "database" | "schema" | "tables" | "views" | "materialized" | "procedures" | "functions" |
  "triggers" | "events" | "sequences" | "indexes" | "queries" | "packages" | "synonyms" | "jobs" | "types" |
  "collections" | "keys" | "topics" | "queues" | "consumers" | "exchanges" | "buckets" | "measurements" |
  "vertices" | "edges" | "services" | "configs" | "nodes" | "vectors" | "documents" | "aliases" | "table";

export interface ObjectNode {
  id: string;
  kind: ObjectKind;
  name?: string;
  children?: ObjectNode[];
  table?: PreviewTable;
  database: string;
}

const postgres: ObjectKind[] = ["tables", "views", "materialized", "procedures", "functions", "triggers", "sequences", "indexes", "types", "queries"];
function objectKinds(c: Connection): ObjectKind[] {
  const { engine } = c;
  const { driver, category } = catalog[engine];
  if (isRedis(engine)) return ["keys"];
  if (["mongodb", "couchdb"].includes(engine)) return ["collections", "views", "queries"];
  if (["elasticsearch", "easysearch", "solr", "meilisearch", "manticoresearch"].includes(engine)) return ["indexes", "aliases", "queries"];
  if (category === "mq") return engine === "rabbitmq" ? ["queues", "exchanges", "consumers"] : ["topics", "consumers"];
  if (category === "registry_config") return engine === "nacos" ? ["configs", "services"] : engine === "consul" ? ["services", "keys"] : ["nodes"];
  if (category === "graph_ai") return ["neo4j", "nebula"].includes(engine) ? ["vertices", "edges", "indexes", "queries"] : ["vectors", "queries"];
  if (category === "timeseries" && ["influxdb", "cnosdb", "victoriametrics"].includes(engine)) return ["measurements", "queries"];
  if (["mysql", "doris", "starrocks", "tidb", "oceanbase", "goldendb"].includes(engine) || driver === "mysql") return ["tables", "views", "procedures", "functions", "triggers", "events", "queries"];
  if (driver === "postgres" || engine === "cockroachdb") return postgres;
  if (["oracle", "dameng", "xugu"].includes(engine)) return ["tables", "views", "materialized", "procedures", "functions", "packages", "triggers", "sequences", "synonyms", "jobs", "types", "queries"];
  if (engine === "sqlserver") return ["tables", "views", "procedures", "functions", "triggers", "sequences", "synonyms", "queries"];
  if (["sqlite", "rqlite", "cloudflare-d1", "turso", "access"].includes(engine)) return ["tables", "views", "indexes", "triggers", "queries"];
  if (["duckdb", "clickhouse"].includes(engine)) return ["tables", "views", "sequences", "indexes", "queries"];
  if (category === "analytics") return ["tables", "views", "materialized", "functions", "queries"];
  return ["tables", "views", "queries"];
}

// Only local fixtures are listed. Different engines expose different kinds of objects.
const examples: Partial<Record<ObjectKind, [string, string[]]>> = {
  keys: ["session:1001", ["key", "type", "ttl"]], topics: ["events", ["partition", "offset", "value"]],
  queues: ["jobs", ["id", "payload"]], exchanges: ["notifications", ["name", "type"]],
  consumers: ["workers", ["group", "offset"]], services: ["gateway", ["service", "address"]],
  configs: ["app.yaml", ["property", "value"]], nodes: ["services", ["path", "value"]],
  vertices: ["Person", ["id", "name"]], edges: ["OWNS", ["source", "target"]],
  vectors: ["embeddings", ["id", "vector"]], measurements: ["cpu", ["time", "usage"]],
};

function objectTables(kind: ObjectKind, c: Connection): PreviewTable[] {
  if (kind === "tables") return tables;
  if (kind === "collections" || (kind === "indexes" && catalog[c.engine].category === "document")) {
    return tables.map(table => ({ name: table.name, columns: [{ name: "_id", type: "string", primary: true },
      { name: "document", type: "json" }], rows: table.rows.map(row => [row[0], JSON.stringify(Object.fromEntries(table.columns.map((col, i) => [col.name, row[i]])))]) }));
  }
  const example = examples[kind];
  if (!example) return [];
  const [name, fields] = example;
  const values: Record<string, string> = { key: name, type: "string", ttl: "3600", vector: "[0.2, 0.5, 0.3]", time: "09:23:00", usage: "31%", address: "127.0.0.1", name: "Lin Chen", service: "gateway", property: "theme", value: "default" };
  return [{ name, columns: fields.map(field => ({ name: field, type: "text" })), rows: [fields.map((field, i) => values[field] ?? String(i + 1))] }];
}

export function databaseNames(c: Connection) {
  const visible = c.options.visibleDbs?.split(/[,，]/).map(name => name.trim()).filter(Boolean);
  const defaults = isRedis(c.engine) ? Array.from({ length: 16 }, (_, i) => "db" + i) :
    isFile(c.engine) ? ["main"] : c.engine === "oracle" ? [c.username.toUpperCase() || "SYSTEM"] :
    catalog[c.engine].driver === "mysql" ? ["app_dev", "analytics", "information_schema", "mysql", "performance_schema"] :
    catalog[c.engine].driver === "postgres" ? ["postgres", "app_dev"] : ["default"];
  const custom = c.database && !isRedis(c.engine) ? [c.database] : [];
  return [...new Set([...(visible?.length ? visible : [...custom, ...defaults]), ...(c.previewDatabases ?? [])])];
}

export function connectionTree(c: Connection): ObjectNode[] {
  const kinds = objectKinds(c);
  const objects = kinds.map(kind => ({ kind, items: objectTables(kind, c) }));
  const { driver, category } = catalog[c.engine];
  const schema = driver === "postgres" || c.engine === "cockroachdb" ? "public" : c.engine === "sqlserver" ? "dbo" : c.engine === "duckdb" ? "main" : "";
  return databaseNames(c).map(database => {
    const id = JSON.stringify([c.id, database]);
    const groups = objects.map(({ kind, items }) => ({
      id: id + "/" + kind, kind, database,
      children: items.map(table => ({ id: id + "/" + kind + "/" + table.name, name: table.name, kind: "table" as const, database, table })),
    }));
    const children = schema ? [{ id: id + "/schema", name: schema, kind: "schema" as const, database, children: groups }] : groups;
    return { id, kind: category === "timeseries" && kinds.includes("measurements") ? "buckets" : "database", name: database, database, children };
  });
}

export function leaves(nodes: ObjectNode[]): ObjectNode[] {
  return nodes.flatMap(node => node.table ? [node] : leaves(node.children ?? []));
}
