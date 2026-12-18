export type MarkdownChunk = { start: number; text: string; fence?: { language: string; content: string } };

// Only cache complete lines. A delimiter at EOF may still grow or turn into
// ordinary text. A retry or a corrected prefix invalidates the entire scan.
export function createMarkdownStream() {
  let previous = "";
  let chunks: MarkdownChunk[] = [];
  let start = 0;
  let offset = 0;
  let blank = false;
  let list = false;
  let math = false;
  let fence: { marker: string; language: string; body: number; indent: number } | undefined;

  return (text: string): MarkdownChunk[] => {
    if (!text.startsWith(previous)) {
      chunks = [];
      start = offset = 0;
      list = blank = math = false;
      fence = undefined;
    }
    previous = text;
    const commit = (end: number) => {
      if (end > start) chunks.push({ start, text: text.slice(start, end) });
      start = end;
      blank = list = false;
    };
    while (offset < text.length) {
      const end = text.indexOf("\n", offset);
      if (end < 0) break;
      const line = text.slice(offset, end).replace(/\r$/, "");
      if (fence) {
        const closing = /^ {0,3}(`{3,}|~{3,})[ \t]*$/.exec(line);
        if (closing?.[1].startsWith(fence.marker)) {
          fence = undefined;
          commit(end + 1);
        }
      } else if (/^\s*$/.test(line)) {
        blank = true;
        if (!math && !list && end - start >= 512) commit(end + 1);
      } else {
        const item = /^ {0,3}(?:[-+*]|\d+[.)])\s/.test(line);
        const continuation = list && (item || /^\s/.test(line));
        const opening = !math && !continuation && /^( {0,3})(`{3,}|~{3,})(.*)$/.exec(line);
        if (opening && !(opening[2][0] === "`" && opening[3].includes("`"))) {
          commit(offset);
          fence = { marker: opening[2], language: opening[3].trim().split(/\s/)[0],
            body: end + 1, indent: opening[1].length };
        } else {
          if (!math && blank && !continuation && !/^\s/.test(line) &&
            (offset - start >= 512 || line.startsWith("|"))) commit(offset);
          if (/^ {0,3}\$\$/.test(line) && !line.trim().slice(2).includes("$$")) math = !math;
          list = item || continuation;
          blank = false;
        }
      }
      offset = end + 1;
    }
    // Reference links and footnotes can resolve across arbitrary block boundaries.
    if (/^ {0,3}\[[^\]\n]+\]:/m.test(text)) return [{ start: 0, text }];
    const result = chunks.slice();
    const tail: MarkdownChunk = { start, text: text.slice(start) };
    if (fence) {
      const closing = /^ {0,3}(`{3,}|~{3,})[ \t]*\r?$/.exec(text.slice(offset));
      if (!closing?.[1].startsWith(fence.marker)) {
        const raw = text.slice(fence.body).replace(/\r?\n$/, "");
        tail.fence = { language: fence.language, content: fence.indent
          ? raw.replace(new RegExp(`^ {1,${fence.indent}}`, "gm"), "") : raw };
      }
    }
    if (tail.text) result.push(tail);
    return result;
  };
}

// Repeat the header only as parser input. The DOM has one table, one header
// and multiple row groups. Ambiguous or incomplete syntax uses normal GFM.
export function tableBatches(text: string) {
  if (!text.startsWith("|")) return;
  const lines = text.trimEnd().split(/\r?\n/);
  if (lines.length < 35 || !/^\|(?:[ \t]*:?-+:?[ \t]*\|)+[ \t]*$/.test(lines[1])) return;
  if (!lines.every(line => line.startsWith("|")) || lines[0].includes("\\") ||
    !lines[0].trimEnd().endsWith("|") || lines[0].split("|").length !== lines[1].split("|").length) return;
  const header = `${lines[0]}\n${lines[1]}\n`;
  const batches: string[] = [];
  for (let i = 2; i < lines.length; i += 32) {
    batches.push(header + lines.slice(i, i + 32).join("\n"));
  }
  return batches;
}
