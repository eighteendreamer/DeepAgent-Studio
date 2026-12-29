import { sshTimingFromDto, sshTimingRequest } from "../remote/SshTimingFields";
import { authenticationFactorRequests, authenticationFactorsFromDto, canSaveSshConnection } from "../remote/SshAuthenticationFields";
import { sshProxyFromDto, sshProxyRequest } from "../remote/SshProxyFields";
import { sshJumpFromDto, sshJumpRequest } from "../remote/SshJumpFields";
import { emptySshConnectionForm as emptyForm, type SshConnectionForm } from "../remote/SshConnectionForm";
import { SshConnectionDialog, SshImportDialog, SshHostTrustManager } from "../remote/DeferredSshDialogs";
import { normalizeSshError } from "../remote/sshError";
import { useSshConnectionConfirmation } from "../remote/SshHostKeyPrompt";
import { Button } from "../shadcn/button";
import { Ellipsis, Laptop, Pencil, Server, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { message } from "../message";

import {
  sshCreateConnection,
  sshListConnections,
  sshRemoveConnection,
  sshExec,
  sshUpdateConnection,
  type SshConnection,
  type SshTestResult,
} from "../../api";

export function ConnectionsSettings({ openSshCreateRequest = 0 }: {
  openSshCreateRequest?: number;
}) {
  const { t } = useTranslation();
  const [connections, setConnections] = useState<SshConnection[]>([]);
  const confirmation = useSshConnectionConfirmation();
  const [trustConnection, setTrustConnection] = useState<SshConnection | null>(null);
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [importOpen, setImportOpen] = useState(false);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [form, setForm] = useState<SshConnectionForm>(emptyForm);
  const [testingId, setTestingId] = useState<string | null>(null);
  const lastOpenCreateRequest = useRef(0);

  const load = () => {
    sshListConnections().then(setConnections).catch(() => setConnections([]));
  };

  useEffect(() => {
    load();
  }, []);

  const openCreate = (value = emptyForm) => {
    setEditingId(null);
    setForm(value);
    setIsModalOpen(true);
  };

  useEffect(() => {
    if (openSshCreateRequest === 0 || lastOpenCreateRequest.current === openSshCreateRequest) return;
    lastOpenCreateRequest.current = openSshCreateRequest;
    openCreate();
  }, [openSshCreateRequest]);

  const openEdit = (conn: SshConnection) => {
    setEditingId(conn.id);
    setForm({
      importPortExplicit: true, importAuthExplicit: true, importJumpExplicit: true,
      name: conn.name,
      host: conn.host,
      port: String(conn.port),
      username: conn.username,
      authType: conn.auth_type === "key_content" ? "content" : conn.auth_type === "key_file" ? "file" : conn.auth_type ?? (conn.key_path ? "file" : "password"),
      authenticationFactors: authenticationFactorsFromDto(conn.authentication_factors ?? []),
      agentFingerprint: conn.agent_fingerprint ?? "",
      proxy: sshProxyFromDto(conn.proxy),
      jump: sshJumpFromDto(conn.jump),
      timing: sshTimingFromDto(conn.timing),
      advanced: conn.advanced ?? { forward_agent: false, agent_provider: "auto", allow_legacy_algorithms: false, x11: null },
      keyPath: conn.key_path || "",
      keyContent: "",
      hasKeyContent: conn.has_key_content ?? false,
      certificatePath: conn.certificate_path || "",
      knownHostsPath: conn.known_hosts_path || "",
      hostKeyPolicy: conn.host_key_policy ?? "strict",
      password: "",
    });
    setIsModalOpen(true);
  };

  const closeModal = () => {
    setIsModalOpen(false);
    setEditingId(null);
    setForm(emptyForm);
  };

  const handleSave = async (connect = false) => {
    if (!canSaveSshConnection(form)) return;

    const port = parseInt(form.port, 10) || 22;
    const authType = form.authType === "content" ? "key_content" : form.authType === "file" ? "key_file" : form.authType;
    const keyPath = form.authType === "file" ? form.keyPath : undefined;
    const password = form.authType === "password" || form.authType === "file" || form.authType === "content" ? form.password : undefined;

    let created: SshConnection | undefined;
    if (editingId) {
      await sshUpdateConnection(
        editingId,
        form.name.trim() || form.host.trim(),
        form.host,
        port,
        form.username,
        authType,
        keyPath,
        password,
        form.knownHostsPath,
        form.hostKeyPolicy,
        form.authType === "file" || form.authType === "content" ? form.certificatePath : undefined,
        form.authType === "content" ? form.keyContent || undefined : undefined,
        form.authType === "chain" ? authenticationFactorRequests(form.authenticationFactors) : undefined,
        sshProxyRequest(form.proxy),
        sshJumpRequest(form.jump),
        sshTimingRequest(form.timing),
        ["agent", "openssh_agent", "pageant"].includes(form.authType) ? form.agentFingerprint ?? "" : undefined,
        form.advanced,
      );
    } else {
      created = await sshCreateConnection(
        form.name.trim() || form.host.trim(),
        form.host,
        port,
        form.username,
        authType,
        keyPath,
        password,
        form.knownHostsPath,
        form.hostKeyPolicy,
        form.authType === "file" || form.authType === "content" ? form.certificatePath : undefined,
        form.authType === "content" ? form.keyContent || undefined : undefined,
        form.authType === "chain" ? authenticationFactorRequests(form.authenticationFactors) : undefined,
        sshProxyRequest(form.proxy),
        sshJumpRequest(form.jump),
        sshTimingRequest(form.timing),
        ["agent", "openssh_agent", "pageant"].includes(form.authType) ? form.agentFingerprint ?? "" : undefined,
        form.advanced,
      );
    }

    closeModal();
    if (!connect || !created) {
      load();
      return;
    }
    const saved = created;
    const id = saved.id;
    setConnections(rows => [{ ...saved, status: "connecting" }, ...rows.filter(row => row.id !== id)]);
    const finish = (status: SshConnection["status"], last_error?: string) => {
      setConnections(rows => rows.map(row => row.id === id ? { ...row, status, last_error } : row));
    };
    setTestingId(id);
    try {
      if (await confirmation.connect(id)) {
        finish("connected");
        message.success(t("settings.connections.connected"));
      } else finish("disconnected");
    } catch (error) {
      const reason = normalizeSshError(error instanceof Error ? error.message : String(error), t);
      finish("error", reason);
      message.error(reason || t("remote.connectFailed"));
    } finally {
      setTestingId(null);
    }
  };

  const handleRemove = async (id: string) => {
    await sshRemoveConnection(id);
    setConnections((prev) => prev.filter((conn) => conn.id !== id));
  };

  const handleTest = async (id: string) => {
    setTestingId(id);
    setConnections((prev) =>
      prev.map((conn) =>
        conn.id === id
          ? { ...conn, status: "connecting", last_error: undefined }
          : conn,
      ),
    );

    try {
      if (!(await confirmation.connect(id))) {
        setConnections((prev) => prev.map((conn) => conn.id === id ? { ...conn, status: "disconnected" } : conn));
        return;
      }
      // Test the same accepted live connection: Once must not open a second,
      // unapproved transport through the legacy standalone test command.
      const output = await sshExec(id, "echo ok");
      const result: SshTestResult = { ok: output.exit_code === 0, latency_ms: output.duration_ms, error: output.exit_code === 0 ? undefined : output.stderr };
      const displayError = normalizeSshError(result.error, t);
      if (result.ok) {
        message.success(
          `${t("settings.connections.testOk")}${
            typeof result.latency_ms === "number" ? ` (${result.latency_ms}ms)` : ""
          }`,
        );
      } else {
        message.error(
          `${t("settings.connections.testFailed")}${
            displayError ? `: ${displayError}` : ""
          }`,
        );
      }
      setConnections((prev) =>
        prev.map((conn) =>
          conn.id === id
            ? {
                ...conn,
                status: result.ok ? "connected" : "error",
                latency_ms: result.latency_ms,
                last_error: result.ok ? undefined : displayError,
              }
            : conn,
        ),
      );
    } catch (error) {
      const errorMessage = normalizeSshError(
        error instanceof Error ? error.message : undefined,
        t,
      );

      message.error(
        `${t("settings.connections.testFailed")}${
          errorMessage ? `: ${errorMessage}` : ""
        }`,
      );
      setConnections((prev) =>
        prev.map((conn) =>
          conn.id === id
            ? {
                ...conn,
                status: "error",
                last_error: errorMessage,
              }
            : conn,
        ),
      );
    } finally {
      setTestingId(null);
    }
  };

  const statusLabel = (status: SshConnection["status"]) => {
    switch (status) {
      case "connected":
        return t("settings.connections.online");
      case "connecting":
        return t("settings.connections.checking");
      case "error":
        return t("settings.connections.offline");
      default:
        return t("settings.connections.unknown");
    }
  };

  const statusClassName = (status: SshConnection["status"]) => {
    switch (status) {
      case "connected":
        return "bg-green-100 text-green-700";
      case "connecting":
        return "bg-yellow-100 text-yellow-700";
      case "error":
        return "bg-red-100 text-red-700";
      default:
        return "bg-gray-100 text-text-secondary";
    }
  };

  return (
    <>
      {confirmation.prompt}
      <div className="preference-heading-row mb-5">
        <h1 className="text-2xl font-semibold text-text-base">
          {t("settings.connections.title")}
        </h1>
        <div className="flex flex-wrap items-center gap-3">
          <Button onPointerEnter={() => void SshConnectionDialog.preload().catch(() => {})}
            onFocus={() => void SshConnectionDialog.preload().catch(() => {})}
            onPointerDown={() => void SshConnectionDialog.preload().catch(() => {})}
            onClick={() => openCreate()}>{t("settings.connections.newSsh")}</Button>
          <Button variant="secondary" onPointerDown={() => void SshImportDialog.preload().catch(() => {})}
            onClick={() => setImportOpen(true)}>{t("settings.connections.configImport.title")}</Button>
        </div>
      </div>

      <div className="mb-6">
        <div className="mb-2.5">
          <h2 className="preference-heading">
            {t("settings.connections.sshConnections")} · {connections.length}
          </h2>
        </div>

        {connections.length === 0 ? (
          <div className="preference-card">
            <div className="flex min-h-28 items-center justify-center gap-2 text-text-secondary" aria-hidden="true">
              <Laptop size={24} /><Ellipsis size={16} /><Server size={24} />
            </div>
          </div>
        ) : (
          <div className="preference-card">
            {connections.map((conn) => (
              <div
                key={conn.id}
                className="py-3.5"
              >
                <div className="flex flex-wrap items-center justify-between gap-4">
                  <div className="flex min-w-0 items-center space-x-3">
                    <div className="flex size-10 shrink-0 items-center justify-center rounded-[14px] bg-[color-mix(in_srgb,var(--theme-accent)_14%,transparent)] text-[color:var(--theme-accent)]">
                      <Server size={18} strokeWidth={1.8} aria-hidden />
                    </div>
                    <div className="min-w-0">
                      <div className="break-all text-sm leading-[22px] font-medium text-text-base">
                        {conn.name}
                      </div>
                      <div className="mt-1 break-all text-[13px] leading-[18px] text-text-secondary">
                        {conn.username}@{conn.host}:{conn.port}
                      </div>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-2">
                    <span
                      className={`rounded-full px-2 py-0.5 text-[11px] ${statusClassName(conn.status)}`}
                    >
                      {statusLabel(conn.status)}
                    </span>
                    <Button size="sm" variant="ghost" onClick={() => setTrustConnection(conn)}>
                      {t("settings.connections.trustManager.title")}
                    </Button>
                    <Button size="sm" variant="secondary"
                      onClick={() => handleTest(conn.id)}
                      disabled={testingId === conn.id}
                    >
                      {testingId === conn.id
                        ? t("settings.connections.testing")
                        : t("settings.connections.test")}
                    </Button>
                    <Button size="sm" variant="ghost" className="gap-1 px-2"
                      onClick={() => openEdit(conn)}
                    >
                      <Pencil size={16} aria-hidden className="text-text-secondary" />{t("settings.connections.edit")}
                    </Button>
                    <Button size="sm" variant="ghost"
                      className="gap-1 px-2 text-destructive"
                      onClick={() => handleRemove(conn.id)}
                    >
                      <Trash2 size={16} aria-hidden className="text-text-secondary" />{t("settings.connections.delete")}
                    </Button>
                  </div>
                </div>
              </div>
            ))}

          </div>
        )}
      </div>

      {isModalOpen && <SshConnectionDialog
        value={form}
        editing={Boolean(editingId)}
        onChange={(change) => setForm((previous) => ({ ...previous, ...change }))}
        onSave={async (connect) => {
          try {
            await handleSave(connect);
          } catch (error) {
            message.error(normalizeSshError(error instanceof Error ? error.message : String(error), t));
          }
        }}
        onClose={closeModal}
      />}
      {importOpen && <SshImportDialog
        onApply={(value) => { setImportOpen(false); openCreate(value); }}
        onClose={() => setImportOpen(false)}
      />}
      {trustConnection && <SshHostTrustManager connection={trustConnection} onClose={() => setTrustConnection(null)} onChanged={load} />}
    </>
  );
}
