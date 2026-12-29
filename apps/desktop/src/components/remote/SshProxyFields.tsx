import { useId } from "react";
import { useTranslation } from "react-i18next";
import type { SshJumpEndpoint, SshProxy, SshProxyRequest } from "../../api";
import { Button } from "../shadcn/arc/button";
import { Input } from "../shadcn/arc/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { PasswordField } from "./SshPasswordField";

export interface SshProxyForm {
  mode: "direct" | "http_connect" | "socks5";
  host: string;
  port: string;
  username: string;
  password: string;
  hasPassword: boolean;
  clearPassword?: boolean;
}

export function sshProxyFromDto(proxy?: SshProxy | null): SshProxyForm {
  return { mode: proxy?.mode ?? "direct", host: proxy?.host ?? "", port: String(proxy?.port ?? 8080),
    username: proxy?.username ?? "", password: "", hasPassword: proxy?.has_password ?? false };
}

export function sshProxyRequest(proxy?: SshProxyForm): SshProxyRequest {
  if (!proxy || proxy.mode === "direct") return { mode: "direct" };
  return { mode: proxy.mode, host: proxy.host.trim(), port: Number(proxy.port),
    username: proxy.username || undefined, password: proxy.clearPassword ? "" : proxy.password || undefined };
}

export function canSaveSshProxy(proxy?: SshProxyForm): boolean {
  if (!proxy || proxy.mode === "direct") return true;
  const port = Number(proxy.port);
  if (!proxy.host.trim() || /[\s/\\]/.test(proxy.host.trim()) || !Number.isInteger(port) || port < 1 || port > 65535) return false;
  if (!proxy.username && proxy.password) return false;
  if (/[\x00-\x1f\x7f]/.test(proxy.username)) return false;
  if (proxy.mode === "http_connect") return !proxy.username.includes(":");
  const bytes = new TextEncoder();
  return !proxy.username || (bytes.encode(proxy.username).length <= 255
    && ((proxy.hasPassword && !proxy.clearPassword && !proxy.password) || (bytes.encode(proxy.password).length > 0 && bytes.encode(proxy.password).length <= 255)));
}

export function isSshRoute(result: { route: string; proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null; jump?: SshJumpEndpoint | null }): boolean {
  if (result.route === "direct") return result.proxy == null && result.jump == null;
  if (result.route === "jump") {
    const jump = result.jump;
    return Boolean(jump?.host && jump.username) && Number.isInteger(jump?.port) && jump!.port > 0 && jump!.port <= 65535
      && (result.proxy == null || ((result.proxy.mode === "http_connect" || result.proxy.mode === "socks5")
        && Boolean(result.proxy.host) && Number.isInteger(result.proxy.port) && result.proxy.port > 0 && result.proxy.port <= 65535));
  }
  if (result.jump != null) return false;
  return (result.route === "http_connect" || result.route === "socks5")
    && result.proxy?.mode === result.route && Boolean(result.proxy.host)
    && Number.isInteger(result.proxy.port) && result.proxy.port > 0 && result.proxy.port <= 65535;
}

export function matchesSshRoute(connection: { proxy?: SshProxy | null; jump?: SshJumpEndpoint | null }, result: { route: string; proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null; jump?: SshJumpEndpoint | null }): boolean {
  const expected = connection.proxy;
  const jump = connection.jump;
  return isSshRoute(result) && result.route === (jump ? "jump" : expected?.mode ?? "direct")
    && (jump ? result.jump?.host === jump.host && result.jump.port === jump.port && result.jump.username === jump.username : result.jump == null) && (expected
    ? result.proxy?.mode === expected.mode && result.proxy.host === expected.host && result.proxy.port === expected.port
    : result.proxy == null);
}

export function SshRouteLabel({ proxy, jump }: { proxy?: Pick<SshProxy, "mode" | "host" | "port"> | null; jump?: SshJumpEndpoint | null }) {
  const { t } = useTranslation();
  const proxyRoute = proxy ? `${proxy.mode === "http_connect" ? "HTTP CONNECT" : "SOCKS5"} · ${proxy.host}:${proxy.port}` : "";
  return <>{[proxyRoute, jump ? `SSH · ${jump.username}@${jump.host}:${jump.port}` : ""].filter(Boolean).join(" → ") || t("settings.connections.proxy.direct")}</>;
}

export function SshProxyFields({ value, onChange }: { value: SshProxyForm; onChange: (value: SshProxyForm) => void }) {
  const id = useId();
  const { t } = useTranslation();
  const label = (key: string) => t(`settings.connections.proxy.${key}`);
  const identity = (change: Partial<SshProxyForm>) => onChange({ ...value, ...change, password: "", hasPassword: false, clearPassword: false });
  const modes = [
    { value: "direct", label: label("direct") },
    { value: "http_connect", label: "HTTP CONNECT" },
    { value: "socks5", label: "SOCKS5" },
  ] as const;

  return <Tabs className="ssh-tabs" value={value.mode} activationMode="manual"
    onValueChange={mode => identity({ mode: mode as SshProxyForm["mode"], port: mode === "socks5" ? "1080" : "8080" })}>
    <TabsList aria-label={label("route")}>
      {modes.map(mode => <TabsTrigger key={mode.value} value={mode.value}>{mode.label}</TabsTrigger>)}
    </TabsList>
    {modes.map(mode => <TabsContent key={mode.value} value={mode.value} forceMount hidden={value.mode !== mode.value}>
      {value.mode === mode.value && mode.value !== "direct" && <div className="space-y-2.5">
        <div className="grid grid-cols-[minmax(0,1fr)_5.5rem] gap-2.5">
          <Input id={`${id}-host`} label={label("host")} value={value.host}
            onChange={event => identity({ host: event.target.value })} placeholder="proxy.example.com" autoComplete="off" />
          <Input id={`${id}-port`} label={label("port")} value={value.port}
            onChange={event => identity({ port: event.target.value })} inputMode="numeric" />
        </div>
        <div className="grid gap-2.5 min-[520px]:grid-cols-2">
          <Input id={`${id}-username`} label={label("username")} value={value.username}
            onChange={event => identity({ username: event.target.value })} autoComplete="off" />
          <PasswordField id={`${id}-password`} label={label("password")} value={value.password}
            onChange={event => onChange({ ...value, password: event.target.value, clearPassword: false })}
            placeholder={t(value.hasPassword ? "settings.connections.savedCredential" : "settings.connections.editor.passwordPlaceholder")} autoComplete="new-password" />
        </div>
        {value.hasPassword && <Button variant="ghost" size="sm"
          onClick={() => onChange({ ...value, password: "", hasPassword: false, clearPassword: true })}>
          {label("clearPassword")}
        </Button>}
      </div>}
    </TabsContent>)}
  </Tabs>;
}
