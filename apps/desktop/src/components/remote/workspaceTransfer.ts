import { previewCopy, submitOperation, type CopyPreview, type CopySpec } from "../../fileWorkspaceApi";
import { remoteTransferSubmit, type FileConflictDecision } from "../../remoteTransfersApi";
import type { FileEndpoint, FilePanelEntry } from "./filePanelModel";

export interface TransferItem {
  source: FileEndpoint;
  destination: FileEndpoint;
  entry: FilePanelEntry;
  target: string;
  existing?: FilePanelEntry;
}

export type Decision = FileConflictDecision["policy"] | "merge" | "cancel";
export interface ServerConflict {
  directory: boolean;
  count: number;
  path: string;
}

export async function enqueueItem(item: TransferItem, ask: (conflict: ServerConflict) => Promise<Decision>, changed: string) {
  const { source, destination, entry, target } = item;
  if (source.kind === "ssh" && destination.kind === "ssh") {
    const spec: CopySpec = { sourceConnectionId: source.connectionId, destinationConnectionId: destination.connectionId,
      sourcePath: entry.path, destinationPath: target, method: "relay", conflict: "ask" };
    let plan = await previewCopy(spec);
    if (entry.isDir && plan.entries[0]?.destination) {
      const decision = await ask({ directory: true, count: 1, path: target });
      if (decision === "cancel" || decision === "skip") return;
      if (decision === "keep_both") {
        // The backend's keep_both policy renames individual files, not directory roots.
        const candidate = target + " (" + crypto.randomUUID().slice(0, 8) + ")";
        plan = await previewCopy({ ...spec, destinationPath: candidate });
        if (plan.entries[0]?.destination) throw Error(changed);
      }
    }
    if (plan.conflicts) {
      const decision = await ask({ directory: false, count: plan.conflicts, path: target });
      if (decision === "cancel" || decision === "merge") return;
      const next = await previewCopy({ ...plan.spec, conflict: decision });
      if (next.sourceGeneration !== plan.sourceGeneration || next.destinationGeneration !== plan.destinationGeneration ||
        JSON.stringify(next.entries) !== JSON.stringify(plan.entries)) throw Error(changed);
      plan = next;
    }
    return submitCopy(plan);
  }
  const upload = source.kind === "local";
  const endpoint = upload ? destination : source;
  if (endpoint.kind !== "ssh") throw Error(changed);
  return remoteTransferSubmit(endpoint.connectionId, {
    direction: upload ? "upload" : "download", localPath: upload ? entry.path : target,
    remotePath: upload ? target : entry.path, conflict: "ask",
  }, { kind: entry.isDir ? "directory" : "file", directoryConflict: "ask" });
}

function submitCopy({ version, spec, sourceGeneration, destinationGeneration, fingerprint }: CopyPreview) {
  return submitOperation({ operation: "copy", request: { version, spec, sourceGeneration, destinationGeneration, fingerprint } });
}
