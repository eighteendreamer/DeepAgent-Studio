import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronDown, Play, Square } from "lucide-react";
import { sshConnectionDetails, sshListForwards, sshStartForward, sshStopForward, type SshConnectionDetails, type SshForwardRequest, type SshForwardTask } from "../../api";
import { message } from "../message";
import { normalizeSshError } from "./sshError";
import { Button } from "../shadcn/button";
import { Checkbox } from "../shadcn/checkbox";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Collapsible, CollapsibleContent, CollapsibleTrigger } from "../shadcn/collapsible";

export interface ForwardForm { kind: SshForwardRequest["kind"]; bindHost: string; bindPort: string; targetHost: string; targetPort: string; allowNonLoopback: boolean }

function ForwardTaskEvents({ events, label }: { events: string[]; label: (key: string) => string }) {
  const [open, setOpen] = useState(false);
  if (!events.length) return null;
  return <Collapsible open={open} onOpenChange={setOpen}>
    <CollapsibleTrigger render={<Button variant="ghost" size="sm" className="h-6 gap-1 px-1 text-[11px]" />}>
      <span>{label("events")}</span>
      <ChevronDown className={`h-3 w-3 transition-transform ${open ? "rotate-180" : ""}`} />
    </CollapsibleTrigger>
    <CollapsibleContent className="space-y-1 pt-1 text-text-secondary">
      {events.map((event, index) => <div key={index} className="break-all">{event}</div>)}
    </CollapsibleContent>
  </Collapsible>;
}

export function forwardingRequest(form: ForwardForm): SshForwardRequest | null {
  const port = (value: string, zero: boolean) => /^\d+$/.test(value) && Number(value) >= (zero ? 0 : 1) && Number(value) <= 65535;
  const host = form.bindHost.trim();
  if (!host || !port(form.bindPort, true)) return null;
  if (!form.allowNonLoopback && host !== "::1" && !/^127\.\d{1,3}\.\d{1,3}\.\d{1,3}$/.test(host)) return null;
  if (form.kind !== "dynamic" && (!form.targetHost.trim() || /\s/.test(form.targetHost) || !port(form.targetPort, false))) return null;
  return { kind: form.kind, bind_host: host, bind_port: Number(form.bindPort),
    target_host: form.kind === "dynamic" ? null : form.targetHost.trim(), target_port: form.kind === "dynamic" ? null : Number(form.targetPort), allow_non_loopback: form.allowNonLoopback };
}

function taskAddress(task: SshForwardTask) {
  return `${task.bind_host}:${task.bind_port} ${task.target_host ? `→ ${task.target_host}:${task.target_port}` : "· SOCKS5"}`;
}

export function SshForwardPanel({ connectionId }: { connectionId: string }) {
  const { t } = useTranslation();
  const label = (key: string) => t(`remote.forwarding.${key}`);
  const [details, setDetails] = useState<SshConnectionDetails | null>(null);
  const [tasks, setTasks] = useState<SshForwardTask[]>([]);
  const [loading, setLoading] = useState(true);
  const [busy, setBusy] = useState(false);
  const [form, setForm] = useState<ForwardForm>({ kind: "local", bindHost: "127.0.0.1", bindPort: "0", targetHost: "127.0.0.1", targetPort: "22", allowNonLoopback: false });
  const active = useRef(true);
  const revision = useRef(0);
  const reportedReadFailure = useRef(false);
  const reportError = (key: string, error: unknown) => {
    const raw = error instanceof Error ? error.message : String(error);
    const reason = raw === `connection lost: ${connectionId}`
      ? label("connectionLost") : normalizeSshError(raw, t);
    message.error(t(`remote.forwarding.${key}`, { reason }));
  };
  const refresh = async () => {
    const round = ++revision.current;
    const isCurrent = () => active.current && revision.current === round;
    try {
      const next = await sshConnectionDetails(connectionId);
      if (!isCurrent()) return;
      const jobs = await sshListForwards(connectionId, next.transport_generation);
      if (!isCurrent()) return;
      setDetails(next);
      setTasks(jobs);
      reportedReadFailure.current = false;
    } catch (error) {
      if (!isCurrent()) return;
      setDetails(null);
      setTasks([]);
      if (!reportedReadFailure.current) {
        reportedReadFailure.current = true;
        reportError("readFailed", error);
      }
    } finally {
      if (isCurrent()) setLoading(false);
    }
  };
  useEffect(() => {
    active.current = true;
    let cancelled = false;
    let timeout: ReturnType<typeof setTimeout>;
    const poll = async () => {
      await refresh();
      if (!cancelled) timeout = setTimeout(() => void poll(), 5000);
    };
    void poll();
    return () => { cancelled = true; active.current = false; ++revision.current; clearTimeout(timeout); };
  }, [connectionId]);
  const patch = (change: Partial<ForwardForm>) => setForm(previous => ({ ...previous, ...change }));
  const request = forwardingRequest(form);
  const negotiation = details ? [
    ...Object.entries(details.algorithms ?? {}),
    ["agent", label(details.agent_forwarding_enabled ? "enabled" : "disabled")],
    ["x11", label(details.x11_forwarding_enabled ? "enabled" : "disabled")],
  ] : [];
  const mutateForward = async (errorKey: "startFailed" | "stopFailed", action: () => Promise<unknown>) => {
    setBusy(true);
    try {
      await action();
      if (active.current) await refresh();
    } catch (error) {
      if (active.current) reportError(errorKey, error);
    } finally {
      if (active.current) setBusy(false);
    }
  };
  const stop = (task: SshForwardTask) => {
    if (!details) return;
    return mutateForward("stopFailed", () => sshStopForward(connectionId, task.transport_generation, task.id));
  };
  const start = () => {
    if (!request || !details) return;
    return mutateForward("startFailed", () => sshStartForward(connectionId, details.transport_generation, request));
  };
  return (
    <section className="min-w-0 space-y-4 py-2 text-text-base" data-ssh-forwarding="true">
      <h2 className="text-sm font-semibold">{label("title")}</h2>
      {details ? (
        <dl className="space-y-2 text-xs">
          {negotiation.map(([key, value]) => (
            <div key={key} className="min-w-0">
              <dt className="text-text-secondary">{label(key)}</dt>
              <dd className="break-words font-mono">{value}</dd>
            </div>
          ))}
        </dl>
      ) : loading && <p role="status" className="text-xs text-text-secondary">{label("loading")}</p>}

      <div className="space-y-2 border-t border-border-theme pt-3">
        <h3 className="text-xs font-semibold">{label("activeForwards")}</h3>
        {details && tasks.length === 0 && <p className="text-xs text-text-secondary">{label("empty")}</p>}
        {tasks.map(task => (
          <div key={task.id} className="space-y-1 border-b border-border-theme pb-2 text-xs">
            <div className="flex items-center justify-between gap-2">
              <span>{label(task.kind)}</span>
              <span className="text-text-secondary">{label(task.status)}</span>
            </div>
            <div className="break-words font-mono">{taskAddress(task)}</div>
            <div className="flex items-center justify-between gap-2">
              <span className="text-text-secondary">{label("channels")}: {task.active_channels}</span>
              {(task.status === "running" || task.status === "error") && (
                <Button type="button" variant="ghost" size="sm" className="h-7 px-1.5" disabled={busy || !details} onClick={() => void stop(task)}>
                  <Square className="size-3" />{label("stop")}
                </Button>
              )}
            </div>
            <div className="flex flex-wrap gap-x-2 font-mono text-text-secondary">
              <span aria-label={label("sentBytes")}>↑ {task.bytes_to_target} B</span>
              <span aria-label={label("receivedBytes")}>↓ {task.bytes_from_target} B</span>
            </div>
            <ForwardTaskEvents events={task.events} label={label} />
          </div>
        ))}
      </div>

      <div className="space-y-2 border-t border-border-theme pt-3">
        <Label htmlFor="ssh-forward-kind">{label("kind")}</Label>
        <Select value={form.kind} onValueChange={kind => patch({ kind: kind as ForwardForm["kind"] })}>
          <SelectTrigger id="ssh-forward-kind" className="w-full"><SelectValue /></SelectTrigger>
          <SelectContent>
            {(["local", "remote", "dynamic"] as const).map(kind => <SelectItem key={kind} value={kind}>{label(kind)}</SelectItem>)}
          </SelectContent>
        </Select>
        <div className="grid grid-cols-[minmax(0,1fr)_minmax(0,5rem)] gap-2">
          <div className="min-w-0 space-y-1">
            <Label htmlFor="ssh-forward-bind">{label("bindHost")}</Label>
            <Input className="px-2" id="ssh-forward-bind" value={form.bindHost} onChange={event => patch({ bindHost: event.target.value, allowNonLoopback: false })} />
          </div>
          <div className="min-w-0 space-y-1">
            <Label htmlFor="ssh-forward-port">{label("bindPort")}</Label>
            <Input className="px-2" id="ssh-forward-port" type="number" min={0} max={65535} value={form.bindPort} onChange={event => patch({ bindPort: event.target.value })} />
          </div>
          {form.kind !== "dynamic" && <>
            <div className="min-w-0 space-y-1">
              <Label htmlFor="ssh-forward-target">{label("targetHost")}</Label>
              <Input className="px-2" id="ssh-forward-target" value={form.targetHost} onChange={event => patch({ targetHost: event.target.value })} />
            </div>
            <div className="min-w-0 space-y-1">
              <Label htmlFor="ssh-forward-target-port">{label("targetPort")}</Label>
              <Input className="px-2" id="ssh-forward-target-port" type="number" min={1} max={65535} value={form.targetPort} onChange={event => patch({ targetPort: event.target.value })} />
            </div>
          </>}
        </div>
        <Label htmlFor="ssh-forward-expose" className="flex items-start gap-2 text-xs leading-snug">
          <Checkbox id="ssh-forward-expose" className="size-[15px] shrink-0" checked={form.allowNonLoopback} onCheckedChange={checked => patch({ allowNonLoopback: checked === true })} />
          {label("expose")}
        </Label>
        <Button type="button" className="gap-[7px] px-3.5" disabled={busy || !request || !details} onClick={() => void start()}>
          <Play size={15} strokeWidth={1.8} aria-hidden="true" />{label("start")}
        </Button>
      </div>
    </section>
  );
}
