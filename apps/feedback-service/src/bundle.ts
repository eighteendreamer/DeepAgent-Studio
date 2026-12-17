import { zipSync, strToU8 } from "fflate";
import type { Bundle } from "./validation.ts";

export function diagnosticZip(report: Bundle): Blob {
  const files: Record<string, string[]> = {
    "operations.jsonl": [], "runtime.jsonl": [], "model-requests.jsonl": [],
    "model-responses.jsonl": [], "tools.jsonl": [], "permissions.jsonl": [], "errors.jsonl": [],
  };
  const {turns,...environment}=report;
  const configuration:unknown[]=[];
  const summary=turns.map(({messages,events,...turn})=>{
    const ref={run:turn.run,number:turn.number};
    const stages:unknown[]=[];
    const issues:unknown[]=[];
    const tools=new Set<string>(),skills=new Set<string>();
    const models=new Set<string>();
    const attempts:unknown[]=[];
    const add=(file:string,row:unknown)=>files[file+".jsonl"].push(JSON.stringify(row));
    const observe=(row:{tool?:string;skill?:string})=>{
      if(row.tool)tools.add(row.tool);
      if(row.skill)skills.add(row.skill);
    };
    for(const [i,message] of messages.entries()){
      const row={...ref,message:i+1,...message};
      add(message.role==="user"?"model-requests":"model-responses",row);
      for(const [j,p] of message.parts.entries())if(p.kind==="tool"){
        observe(p);
        add("tools",{...ref,message:i+1,part:j+1,...p});
      }
    }
    for(const e of events){
      const row={...ref,...e};
      add("runtime",row);
      const id={...ref,index:e.index,at_ms:e.at_ms,ms:e.ms,source:e.source,step:e.step,attempt:e.attempt};
      if(e.model)models.add(e.model);
      if(e.event==="responses_attempt_receipt" || e.event==="model_attempt_receipt"){
        attempts.push({...id,protocol:e.wire?.endpoint ?? e.request?.protocol,provider:e.wire?.provider,
          duration_ms:e.duration_ms,first_byte_ms:e.first_byte_ms,first_visible_token_ms:e.first_visible_token_ms,
          stage:e.stage,http_status:e.http_status,provider_code:e.provider_code,error:e.error,finish_reason:e.response?.finish_reason});
      }
      if(e.view || e.event.startsWith("cancel.") || e.event==="run_requested") add("operations",row);
      if(["effective_profile","registry_ready","capability.snapshot","run_config_overlay_loaded","setup.completed","hooks_registered"].includes(e.event))configuration.push(row);
      if(e.event==="run_preparation_phase")stages.push({...id,phase:e.operation,duration_ms:e.duration_ms});
      if(e.request || e.wire) add("model-requests",{...id,request:e.request,wire:e.wire,bytes:e.request_bytes,partial:e.partial});
      if(/request_started|sampling_resolved|user_prompt_submit|model_side_call_started/.test(e.event)) add("model-requests",row);
      if(e.response || /attempt_receipt|request_completed|responses_(?!request_started|sampling_resolved)|first_token|attempt_reset|delta|usage|model_side_call_finished/.test(e.event)){
        const {request,wire,...response}=row;
        add("model-responses",response);
      }
      if(e.tool || e.skill || /tool|mcp|hook|skill|subagent|web_search/.test(e.event)){
        observe(e);
        add("tools",row);
      }
      if(/approval|permission|sandbox|tool_blocked|tool_action|effective_profile|capability\.snapshot|policy/.test(e.event))add("permissions",row);
      if(e.error || e.level==="error" || e.ok===false || e.action==="ui_error" || e.action==="unhandled_rejection" ||
          /failed|blocked|denied|incomplete|cancelled|expired/.test(e.event) || ["denied","failed","blocked","expired"].includes(e.state??"") || e.sequence_gap){
        add("errors",row);
        issues.push({...id,event:e.event,error:e.error,tool:e.tool,call:e.call,stage:e.stage,http_status:e.http_status,provider_code:e.provider_code,causes:e.causes});
      }
    }
    return {...turn,messages:messages.length,events:events.length,models:[...models],attempts,tools:[...tools],skills:[...skills],issues,stages};
  });
  const entries:Record<string,Uint8Array>={
    "summary.json":strToU8(JSON.stringify({...environment,turns:summary},null,2)),
    "environment.json":strToU8(JSON.stringify({...environment,configuration},null,2)),
  };
  for(const [file,lines] of Object.entries(files))entries[file]=strToU8(lines.length?lines.join("\n")+"\n":"");
  return new Blob([new Uint8Array(zipSync(entries,{level:3}))],{type:"application/zip"});
}
