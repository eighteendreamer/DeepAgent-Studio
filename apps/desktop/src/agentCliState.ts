import type { AgentCliStatus } from "./agentCliTypes";

interface Api {
  read: () => Promise<AgentCliStatus>;
  refresh: () => Promise<AgentCliStatus>;
  setEnabled: (id: string, enabled: boolean) => Promise<AgentCliStatus>;
}
interface State { status: AgentCliStatus | null; error: string | null }

/** One retained settings snapshot; late reads cannot undo newer operations. */
export function createAgentCliController(api: Api) {
  let state: State = { status: null, error: null };
  let revision = 0;
  let pending: Promise<void> | null = null;
  const subscribers = new Set<() => void>();
  const publish = (next: State) => { state = next; subscribers.forEach(listener => listener()); };
  const request = async (action: () => Promise<AgentCliStatus>, token: number) => {
    try {
      const status = await action();
      if (token === revision) publish({ status, error: status.last_error });
    } catch (error) {
      if (token === revision) publish({ ...state, error: String(error instanceof Error ? error.message : error) });
      throw error;
    }
  };
  const controller = {
    getSnapshot: () => state,
    subscribe: (listener: () => void) => { subscribers.add(listener); return () => { subscribers.delete(listener); }; },
    load: (): Promise<void> => {
      if (pending) return pending;
      if (state.status) return Promise.resolve();
      const task = request(api.read, revision).finally(() => { if (pending === task) pending = null; });
      pending = task;
      return task;
    },
    reload: (): Promise<void> => {
      revision++; pending = null;
      return request(api.read, revision);
    },
    refresh: (): Promise<void> => {
      revision++; pending = null;
      return request(api.refresh, revision);
    },
    setEnabled: (id: string, enabled: boolean): Promise<void> => {
      revision++; pending = null;
      return request(() => api.setEnabled(id, enabled), revision);
    },
  };
  return controller;
}
