import type { SshAdvancedOptions, SshHostKeyPolicy } from "../../api";
import { defaultSshAdvanced } from "./SshAdvancedFields";
import type { SshConfigImportForm } from "./SshConfigImport";
import { sshJumpFromDto } from "./SshJumpFields";
import { sshProxyFromDto, type SshProxyForm } from "./SshProxyFields";
import { sshTimingFromDto, type SshTimingForm } from "./SshTimingFields";

export interface SshConnectionForm extends SshConfigImportForm {
  proxy: SshProxyForm;
  timing: SshTimingForm;
  advanced: SshAdvancedOptions;
  knownHostsPath: string;
  hostKeyPolicy: SshHostKeyPolicy;
}

export const emptySshConnectionForm: SshConnectionForm = {
  proxy: sshProxyFromDto(),
  jump: sshJumpFromDto(),
  timing: sshTimingFromDto(),
  advanced: defaultSshAdvanced,
  authenticationFactors: [],
  name: "",
  host: "",
  port: "22",
  username: "",
  authType: "password",
  keyPath: "",
  keyContent: "",
  hasKeyContent: false,
  certificatePath: "",
  knownHostsPath: "",
  hostKeyPolicy: "strict",
  password: "",
};
