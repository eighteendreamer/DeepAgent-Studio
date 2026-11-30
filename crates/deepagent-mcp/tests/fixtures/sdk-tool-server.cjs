// One synthetic RPC behavior shared by the real stdio and HTTP pipeline gates.
const fs = require('node:fs');
const [mode, report, marker, ready, breakPage] = process.argv.slice(2);
const streams = new Set();
const held = new Map();
let revision = fs.existsSync(marker) ? 2 : 0;
let sessions = 0;
const inspect = 'inspect/页面';
const log = value => fs.appendFileSync(report, JSON.stringify(value) + '\n');
const emit = message => {
  if (mode === 'stdio') process.stdout.write(JSON.stringify(message) + '\n');
  else for (const stream of streams) stream.write('data: ' + JSON.stringify(message) + '\n\n');
};
function disconnect(send) {
  fs.writeFileSync(marker, 'effect committed; reply lost');
  revision = 2;
  if (mode === 'stdio') process.exit(7);
  send(undefined, true);
}
function handle(request, send) {
  log(request);
  const result = value => send({jsonrpc:'2.0', id:request.id, result:value});
  switch (request.method) {
    case 'initialize':
      sessions++;
      result({protocolVersion:'2025-06-18', capabilities:{tools:{listChanged:true}},
        serverInfo:{name:'sdk-tool-pipeline',version:'1'}, instructions:'Synthetic server instructions'});
      return;
    case 'notifications/initialized': send(); return;
    case 'notifications/cancelled': {
      const close = held.get(request.params.requestId);
      if (close) { held.delete(request.params.requestId); close(); }
      send(); return;
    }
    case 'ping': result({}); return;
    case 'tools/list':
      if (request.params?.cursor === undefined) {
        result({tools:[
          {name:inspect,description:'revision '+revision,inputSchema:{type:'object',required:['mode'],properties:{mode:{type:'string'}},additionalProperties:false}},
          {name:'missing-schema'}, {name:'bad-schema',inputSchema:{type:7}}
        ], nextCursor:'page:二'});
      } else {
        if (request.params.cursor !== 'page:二') throw new Error('opaque cursor changed');
        if (breakPage === 'yes' && !fs.existsSync(marker)) { disconnect(send); return; }
        result({tools:[{name:revision === 0?'before':revision === 1?'after':'after_restart',inputSchema:{type:'object'}}]});
      }
      return;
    case 'tools/call': {
      if (request.params.name !== inspect) throw new Error('alias was used as raw tool name');
      const action = request.params.arguments.mode;
      if (action === 'hold') { held.set(request.id, () => send(undefined, true)); return; }
      if (action === 'disconnect' && !fs.existsSync(marker)) { disconnect(send); return; }
      if (action === 'rpc_error') {
        send({jsonrpc:'2.0',id:request.id,error:{code:-32602,message:'synthetic argument failure',data:{futureError:17}}});
        return;
      }
      const content = [{type:'text',text:'public evidence',futureText:{n:19}}];
      if (action === 'image') content.push({type:'image',mimeType:'image/png',data:'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jKXcAAAAASUVORK5CYII='});
      content.push({type:'vendor:future',value:23});
      result({content,isError:action==='tool_error',structuredContent:{_meta:'public business'},
        _meta:{owner:'PRIVATE_SDK_PIPELINE_CANARY'},futureResult:{n:29}});
      if (action === 'advance') {
        revision = 1;
        emit({jsonrpc:'2.0',method:'notifications/tools/list_changed'});
      }
      return;
    }
    default: throw new Error('unexpected method '+request.method);
  }
}
if (mode === 'stdio') {
  require('node:readline').createInterface({input:process.stdin}).on('line', line => {
    const request = JSON.parse(line);
    handle(request, message => { if (message) process.stdout.write(JSON.stringify(message)+'\n'); });
  });
} else {
  const server = require('node:http').createServer((request, response) => {
    if (request.method === 'GET') {
      log({method:'fixture/get'});
      response.writeHead(200, {'Content-Type':'text/event-stream'});
      response.write(': ready\n\n');
      streams.add(response);
      request.on('close', () => streams.delete(response));
      return;
    }
    if (request.method === 'DELETE') { response.writeHead(204);response.end();return; }
    let body = '';
    request.on('data', chunk => { body += chunk; if (body.length > 65536) request.destroy(); });
    request.on('end', () => {
      const rpc = JSON.parse(body);
      handle(rpc, (message, lost) => {
        if (lost) { response.destroy();return; }
        if (!message) { response.writeHead(202);response.end();return; }
        const headers = {'Content-Type':'application/json'};
        if (rpc.method === 'initialize') headers['Mcp-Session-Id'] = 'fixture-session-'+sessions;
        response.writeHead(200, headers);
        response.end(JSON.stringify(message));
      });
    });
  });
  server.listen(0,'127.0.0.1',() => fs.writeFileSync(ready,'http://localhost:'+server.address().port+'/mcp'));
}
