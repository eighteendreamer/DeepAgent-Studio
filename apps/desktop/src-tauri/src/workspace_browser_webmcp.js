// Runs on the active top-level document. Only a registration snapshot can be invoked.
function workspaceWebMcp(request) {
  const context = document.modelContext ?? navigator.modelContext;
  if (!isSecureContext || window.top !== window || !context?.getTools || !context?.executeTool) {
    return { error: 'WebMCP unavailable on this page' };
  }
  let state = document.__deepagentWebMcp;
  if (!state) {
    state = { tools: new Map(), jobs: new Map(), revision: 0 };
    Object.defineProperty(document, '__deepagentWebMcp', { value: state });
    const reset = () => {
      state.revision++;
      state.tools.clear();
      for (const job of state.jobs.values()) {
        job.controller.abort();
        job.result = { error: 'WebMCP registration changed' };
      }
    };
    context.addEventListener('toolchange', reset);
    window.addEventListener('pagehide', reset);
  }
  const { id, action } = request;
  const pending = state.jobs.get(id);
  if (action === 'cancel') {
    pending?.controller.abort();
    state.jobs.delete(id);
    return {};
  }
  if (action === 'poll') {
    if (!pending) return { error: 'WebMCP document changed' };
    if (pending.result) state.jobs.delete(id);
    return pending.result ?? { pending: true };
  }

  const revision = state.revision;
  const controller = new AbortController();
  const job = { controller };
  state.jobs.set(id, job);
  const run = async () => {
    if (action === 'webmcp_list_tools') {
      const tools = await context.getTools();
      if (controller.signal.aborted || revision !== state.revision) throw Error();
      state.tools.clear();
      const results = [];
      for (const tool of tools) {
        if (tool.source !== window || tool.origin !== location.origin || tool.annotations?.debugging ||
            typeof tool.name !== 'string' || tool.name.length > 128 || typeof tool.description !== 'string') continue;
        const ref = id + '-' + results.length;
        const schema = tool.inputSchema ?? { type: 'object', properties: {} };
        if (JSON.stringify(schema).length > 4096) continue;
        state.tools.set(ref, tool);
        results.push({ ref, name: tool.name, description: tool.description.slice(0, 400), schema });
        if (results.length === 16) break;
      }
      return { tools: results };
    }
    const tool = state.tools.get(request.ref);
    if (!tool || tool.name !== request.name || tool.source !== window || tool.origin !== location.origin) {
      return { error: 'WebMCP registration expired; list tools again' };
    }
    const result = await context.executeTool(tool, request.input, { signal: controller.signal });
    if (typeof result !== 'string' || result.length > 16000) return { error: 'Unsupported WebMCP result' };
    return { result };
  };
  run().then(result => {
    job.result = controller.signal.aborted || revision !== state.revision
      ? { error: 'WebMCP registration changed' } : result;
  }).catch(() => {
    job.result = { error: controller.signal.aborted ? 'WebMCP cancelled' : 'WebMCP request failed' };
  });
  return { pending: true };
}
