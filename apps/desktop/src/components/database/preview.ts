export interface Connection {
  name: string;
  engine: string;
  host: string;
  port: number;
  database: string;
  username: string;
}

export interface PreviewTable {
  name: string;
  columns: { name: string; type: string; primary?: boolean }[];
  rows: (string | number)[][];
}

export const demo: Connection = {
  name: "Studio Demo", engine: "PostgreSQL", host: "localhost", port: 5432, database: "studio_dev", username: "studio",
};

const id = { name: "id", type: "bigint", primary: true };
const created = { name: "created_at", type: "timestamp" };
const names = [
  "Lin Chen", "Mia Wang", "Ethan Li", "Sofia Park", "Noah Wu", "Isla Zhou",
  "Alex Kim", "Olivia Xu", "Lucas Yang", "Maya Patel", "Felix Liu", "Chloe Sun",
  "Hugo Zhang", "Ella Zhao", "James Lin", "Avery Davis", "Liam Ho", "Leah Tang",
  "Henry Song", "Aria Lu", "Leo Shen", "Nora Yu", "Owen Gu", "Ada Lee",
];
const projects = ["Studio Desktop", "Design System", "API Gateway", "Documentation", "Mobile Client", "Analytics"];
const twoDigits = (value: number) => String(value).padStart(2, "0");
const timestamp = (i: number) => `2026-12-${twoDigits(i + 1)} ${twoDigits(9 + i % 9)}:${twoDigits((i * 17 + 23) % 60)}:00`;

export const tables: PreviewTable[] = [
  {
    name: "users",
    columns: [id, { name: "name", type: "varchar(80)" }, { name: "email", type: "varchar(255)" },
      { name: "role", type: "varchar(32)" }, { name: "status", type: "varchar(16)" }, created],
    rows: names.map((name, i) => [
      1001 + i, name, name.toLowerCase().replace(" ", ".") + "@example.com",
      ["admin", "editor", "viewer", "editor", "viewer"][i % 5], i % 5 === 3 ? "inactive" : "active", timestamp(i),
    ]),
  },
  {
    name: "projects",
    columns: [id, { name: "name", type: "varchar(120)" }, { name: "owner_id", type: "bigint" }, created],
    rows: projects.map((name, i) => [201 + i, name, 1001 + i, timestamp(i + 6)]),
  },
  {
    name: "activity_logs",
    columns: [id, { name: "user_id", type: "bigint" }, { name: "project_id", type: "bigint" },
      { name: "action", type: "text" }, created],
    rows: names.map((_, i) => [5001 + i, 1001 + i, 201 + i % projects.length, ["view", "update", "export"][i % 3], timestamp(i)]),
  },
];
