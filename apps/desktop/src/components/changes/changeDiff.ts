export type ChangeDiffLine = {
  kind: "context" | "add" | "remove" | "hunk" | "meta";
  text: string;
  oldLine: number | null;
  newLine: number | null;
  omittedLines?: number;
};
export type ChangeDiffRow = ChangeDiffLine | { kind: "fold"; rows: ChangeDiffLine[]; key: number };

/** Parse unified patches; line numbers belong to files, never the patch itself. */
export function parseChangeDiff(text: string): ChangeDiffLine[] {
  let oldLine = 1, newLine = 1, inHunk = false;
  const rows: ChangeDiffLine[] = [];
  const lines = text.replace(/\n$/, "").split("\n");
  for (const line of lines) {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (hunk) {
      const nextOld = Number(hunk[1]);
      rows.push({ kind: "hunk", text: line, oldLine: null, newLine: null,
        omittedLines: Math.max(0, nextOld - oldLine) });
      oldLine = nextOld; newLine = Number(hunk[2]); inHunk = true;
    } else if (inHunk && line.startsWith("+")) {
      rows.push({ kind: "add", text: line.slice(1), oldLine: null, newLine: newLine++ });
    } else if (inHunk && line.startsWith("-")) {
      rows.push({ kind: "remove", text: line.slice(1), oldLine: oldLine++, newLine: null });
    } else if (inHunk && line.startsWith(" ")) {
      rows.push({ kind: "context", text: line.slice(1), oldLine: oldLine++, newLine: newLine++ });
    } else if (line.startsWith("\\") || /^(Binary files|GIT binary patch|rename |similarity index)/.test(line)) {
      rows.push({ kind: "meta", text: line, oldLine: null, newLine: null });
    }
  }
  return rows;
}

export function foldChangeContext(rows: ChangeDiffLine[], radius = 3): ChangeDiffRow[] {
  const result: ChangeDiffRow[] = [];
  for (let i = 0; i < rows.length;) {
    if (rows[i].kind !== "context") { result.push(rows[i++]); continue; }
    let end = i;
    while (end < rows.length && rows[end].kind === "context") end++;
    const context = rows.slice(i, end);
    if (context.length > radius * 2 + 2) {
      result.push(...context.slice(0, radius), { kind: "fold", rows: context.slice(radius, -radius), key: i }, ...context.slice(-radius));
    } else result.push(...context);
    i = end;
  }
  return result;
}
