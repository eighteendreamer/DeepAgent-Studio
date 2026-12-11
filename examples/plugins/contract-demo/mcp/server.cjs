#!/usr/bin/env node
'use strict';

const readline = require('node:readline');

const tools = [{
  name: 'get_workspace_info',
  description: 'Return a small example result from the Contract Demo plugin.',
  inputSchema: {
    type: 'object',
    properties: {},
    additionalProperties: false,
  },
}];

const reply = (id, result) => {
  process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id, result })}\n`);
};

readline.createInterface({ input: process.stdin }).on('line', (line) => {
  let request;
  try {
    request = JSON.parse(line);
  } catch {
    return;
  }
  if (request.id === undefined) return;

  switch (request.method) {
    case 'initialize':
      reply(request.id, {
        protocolVersion: request.params?.protocolVersion ?? '2024-11-05',
        capabilities: { tools: {} },
        serverInfo: { name: 'contract-demo', version: '1.0.0' },
        instructions: 'Use get_workspace_info to inspect the sample plugin result.',
      });
      break;
    case 'tools/list':
      reply(request.id, { tools });
      break;
    case 'tools/call':
      if (request.params?.name !== 'get_workspace_info') {
        reply(request.id, {
          content: [{ type: 'text', text: 'Unknown Contract Demo tool.' }],
          isError: true,
        });
        break;
      }
      reply(request.id, {
        content: [{
          type: 'text',
          text: JSON.stringify({
            source: 'contract-demo plugin',
            message: 'The external plugin MCP tool is available.',
          }),
        }],
      });
      break;
    default:
      reply(request.id, {});
  }
});
