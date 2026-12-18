// The server deduplicates by payload digest. Freeze the chosen bytes for every
// retry of the same draft, even if an encoder timed out on the first attempt.
const prepared = new WeakMap<File, Promise<File>>();

function compress(file: File): Promise<File> {
  if (file.size < 64 * 1024 || typeof Worker === "undefined" || typeof OffscreenCanvas === "undefined") {
    return Promise.resolve(file);
  }
  return new Promise<File>(resolve => {
    let worker: Worker | undefined;
    const finish = (result: File | null) => {
      clearTimeout(timer);
      worker?.terminate();
      resolve(result ?? file);
    };
    const timer = setTimeout(() => finish(null), 2000);
    try {
      worker = new Worker(new URL("./screenshot.worker.ts", import.meta.url), { type: "module" });
      worker.onmessage = ({ data }: MessageEvent<File | null>) => finish(data);
      worker.onerror = worker.onmessageerror = () => finish(null);
      worker.postMessage(file);
    } catch {
      finish(null);
    }
  });
}

export function prepareScreenshot(file: File) {
  let task = prepared.get(file);
  if (!task) {
    task = compress(file);
    prepared.set(file, task);
  }
  return task;
}
