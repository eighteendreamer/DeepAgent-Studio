import {getInvoke} from "./api";
import type {AgentCliManagementRequest, AgentCliManagementPreview, AgentCliManagementOutcome} from "./agentCliTypes";

function invoke<T>(command:string,args:Record<string,unknown>):Promise<T> {
  const transport=getInvoke();
  if(!transport) return Promise.reject(new Error("子代理管理需要桌面运行环境"));
  return transport<T>(command,args);
}
export const agentCliManagement = {
  preview: (request:AgentCliManagementRequest)=>invoke<AgentCliManagementPreview>("agent_cli_preview",{request}),
  apply: (previewId:string)=>invoke<AgentCliManagementOutcome>("agent_cli_apply",{previewId}),
  cancel: (id:string)=>invoke<boolean>("agent_cli_cancel",{id}),
};
