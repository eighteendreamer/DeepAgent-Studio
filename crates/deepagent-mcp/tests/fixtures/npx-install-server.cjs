const fs=require('node:fs'),path=require('node:path');
const cache=process.env.NPM_CONFIG_CACHE;
if(!cache) throw new Error('host did not isolate the implicit npx install');
const install=path.join(cache,'_npx','fixture');
fs.mkdirSync(path.join(install,'node_modules','fixture'),{recursive:true});
const reused=fs.existsSync(path.join(cache,'fixture-state'));
fs.writeFileSync(path.join(cache,'fixture-state'),'installed');
fs.writeFileSync(process.env.NPX_REPORT,JSON.stringify({cache,reused}));
if(process.env.NPX_MODE==='hang') setInterval(()=>{},1000);
else {
 fs.writeFileSync(path.join(install,'package.json'),'{}');
 require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
  const req=JSON.parse(line);
  const result=req.method==='initialize'?{
   protocolVersion:req.params.protocolVersion,capabilities:{tools:{}},serverInfo:{name:'npx-fixture',version:'1'}
  }:req.method==='tools/list'?{tools:[]}:null;
  if(req.id!==undefined) process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:req.id,result})+'\n');
 });
}
