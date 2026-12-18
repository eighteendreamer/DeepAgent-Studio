export type CodeToken = [text: string, classes: string];
type Job = { language: string; content: string; accept?: (tokens: CodeToken[]) => void };
const queue: Job[] = [];
let worker: Worker | undefined;
let active: Job | undefined;

// Only one parse is in flight. Unmounted rows release their callbacks and
// queued source immediately, even when a previous grammar is slow.
function pump() {
  if (active || !queue.length) return;
  const job = queue.shift()!;
  active = job;
  const finish = (tokens?: CodeToken[] | null) => {
    if (active !== job) return;
    clearTimeout(timeout);
    if (tokens === undefined) {
      worker?.terminate();
      worker = undefined;
    }
    active = undefined;
    if (tokens) job.accept?.(tokens);
    if (worker) worker.onmessage = worker.onerror = worker.onmessageerror = null;
    pump();
  };
  const timeout = setTimeout(() => finish(), 4000);
  try {
    worker ??= new Worker(new URL("./highlightCode.worker.ts", import.meta.url), { type: "module" });
    worker.onmessage = ({ data }: MessageEvent<CodeToken[] | null>) => finish(data);
    worker.onerror = worker.onmessageerror = () => finish();
    worker.postMessage({ language: job.language, content: job.content });
  } catch {
    finish();
  }
}

export function highlightCode(language: string, content: string, accept: (tokens: CodeToken[]) => void) {
  const job: Job = { language, content, accept };
  queue.push(job);
  pump();
  return () => {
    job.accept = undefined;
    const index = queue.indexOf(job);
    if (index >= 0) queue.splice(index, 1);
  };
}
