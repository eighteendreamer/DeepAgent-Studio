import { sshTimingFromDto, sshTimingRequest } from "./SshTimingFields";
import { authenticationFactorRequests, authenticationFactorsFromDto, canSaveSshConnection } from "./SshAuthenticationFields";
import { sshProxyFromDto, sshProxyRequest } from "./SshProxyFields";
import { sshJumpFromDto, sshJumpRequest } from "./SshJumpFields";
import { emptySshConnectionForm as emptyForm, SshConnectionDialog, SshDialog, SshImportDialog, type SshConnectionForm } from "./SshConnectionDialog";
import { Button } from "../shadcn/button";
import { DialogFooter } from "../shadcn/dialog";
import { SshHostTrustManager } from "./SshHostTrustManager";
import { useSshConnectionConfirmation } from "./SshHostKeyPrompt";
import { SshForwardPanel } from "./SshForwardPanel";
import { HoverInfo } from "../ui/HoverInfo";
import {
  ArrowLeft,
  ChevronDown,
  Loader2,
  Pencil,
  Plus,
  Server,
  Trash2,
} from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { message } from "../message";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "../shadcn/context-menu";
import { normalizeSshError } from "../settings/ConnectionsSettings";
import {
  pickSshIdentityFile,
  sshCreateConnection,
  sshListConnections,
  sshRemoveConnection,
  sshUpdateConnection,
  type SshConnection,
} from "../../api";

type ManagerMode = "list" | "create" | "edit" | "import";

interface RemoteSidebarProps {
  selected: SshConnection | null;
  connectRequestId: string | null;
  onConnectRequestHandled: () => void;
  onSelect: (conn: SshConnection) => void;
  onBack: () => void;
}

const statusDotClassName = (status: SshConnection["status"]) => {
  switch (status) {
    case "connected":
      return "bg-green-500";
    case "connecting":
      return "bg-yellow-400";
    case "error":
      return "bg-red-400";
    default:
      return "bg-gray-300";
  }
};

export function RemoteSidebar({
  selected,
  connectRequestId,
  onConnectRequestHandled,
  onSelect,
  onBack,
}: RemoteSidebarProps) {
  const { t } = useTranslation();
  const [connections, setConnections] = useState<SshConnection[]>([]);
  const [connectingId, setConnectingId] = useState<string | null>(null);
  const selectionAttempt = useRef<{ id: string } | null>(null);
  const [managerOpen, setManagerOpen] = useState(false);
  const confirmation = useSshConnectionConfirmation();
  const [trustConnection, setTrustConnection] = useState<SshConnection | null>(null);
  const [managerMode, setManagerMode] = useState<ManagerMode>("list");
  const [form, setForm] = useState<SshConnectionForm>(emptyForm);
  const [confirmingDelete, setConfirmingDelete] = useState<string | null>(null);
  const [editingConn, setEditingConn] = useState<SshConnection | null>(null);

  const loadConnections = () => {
    sshListConnections()
      .then(setConnections)
      .catch(() => setConnections([]));
  };

  useEffect(() => {
    loadConnections();
    return () => { selectionAttempt.current = null; };
  }, []);

  const handleSelect = async (conn: SshConnection) => {
    if (selectionAttempt.current?.id === conn.id) return;
    const attempt = { id: conn.id };
    selectionAttempt.current = attempt;
    setManagerOpen(false);
    setConnectingId(conn.id);
    try {
      // A saved row can say connected after a reachability probe or restart.
      // Only the shared confirmation flow proves there is a live transport.
      const connected = await confirmation.connect(conn.id);
      if (!connected || selectionAttempt.current !== attempt) return;
      onSelect({ ...conn, status: "connected", last_error: undefined });
      setConnections(previous => previous.map(row => row.id === conn.id
        ? { ...row, status: "connected", last_error: undefined } : row));
    } catch (error) {
      if (selectionAttempt.current !== attempt) return;
      const displayError = normalizeSshError(
        error instanceof Error ? error.message : String(error), t,
      );
      setConnections(previous => previous.map(row => row.id === conn.id
        ? { ...row, status: "error", last_error: displayError } : row));
      message.error(`${t("remote.connectFailed")}: ${displayError}`);
    } finally {
      if (selectionAttempt.current === attempt) {
        selectionAttempt.current = null;
        setConnectingId(null);
      }
    }
  };

  useEffect(() => {
    if (!connectRequestId) return;
    let cancelled = false;
    void sshListConnections().then(rows => {
      if (cancelled) return;
      setConnections(rows);
      const requested = rows.find(connection => connection.id === connectRequestId);
      onConnectRequestHandled();
      if (requested) void handleSelect(requested);
      else message.error("找不到所选 SSH 连接，请检查连接列表。");
    }).catch(error => {
      if (cancelled) return;
      onConnectRequestHandled();
      message.error(`读取 SSH 连接失败：${String(error)}`);
    });
    return () => { cancelled = true; };
  }, [connectRequestId]);

  const handlePickKeyFile = async () => {
    const selectedPath = await pickSshIdentityFile();
    if (!selectedPath) return;
    setForm((prev) => ({ ...prev, keyPath: selectedPath }));
  };

  const handlePickCertificateFile = async () => {
    const selectedPath = await pickSshIdentityFile("certificate");
    if (!selectedPath) return;
    setForm((prev) => ({ ...prev, certificatePath: selectedPath }));
  };

  const handleSave = async () => {
    if (!canSaveSshConnection(form)) return;
    const isEditing = managerMode === "edit";
    const authType = form.authType === "content" ? "key_content" : form.authType === "file" ? "key_file" : form.authType;
    const keyPath = form.authType === "file" ? form.keyPath : undefined;
    const password = form.authType === "password" || form.authType === "file" || form.authType === "content" ? form.password : undefined;
    try {
      if (isEditing && editingConn) {
        await sshUpdateConnection(
          editingConn.id,
          form.name,
          form.host,
          parseInt(form.port, 10) || 22,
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
        const created = await sshCreateConnection(
          form.name,
          form.host,
          parseInt(form.port, 10) || 22,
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
        void handleSelect(created);
      }
      setForm(emptyForm);
      setEditingConn(null);
      setManagerMode("list");
      loadConnections();
    } catch (error) {
      const displayError = normalizeSshError(
        error instanceof Error ? error.message : String(error),
        t,
      );
      message.error(
        `${t(isEditing ? "remote.updateFailed" : "remote.createFailed")}: ${displayError}`,
      );
    }
  };

  // 与设置页 ConnectionsSettings.openEdit 同一预填规则：密码不回显，
  // 密码型连接保存时必须重填（validate_config 拒绝空密码）。
  const startEdit = (conn: SshConnection) => {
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
    setEditingConn(conn);
    setManagerMode("edit");
  };

  const handleDeleteConnection = async (conn: SshConnection) => {
    try {
      await sshRemoveConnection(conn.id);
      loadConnections();
    } catch (error) {
      const displayError = normalizeSshError(
        error instanceof Error ? error.message : String(error),
        t,
      );
      message.error(`${t("remote.deleteFailed")}: ${displayError}`);
    }
  };

  const statusLabel = (status: SshConnection["status"]) => {
    switch (status) {
      case "connected":
        return t("settings.connections.online");
      case "connecting":
        return t("settings.connections.checking");
      default:
        return t("settings.connections.offline");
    }
  };

  // 第一次点击保持菜单打开，第二次确认删除连接。
  const deleteConnectionMenuItem = (conn: SshConnection) => (
    <ContextMenuItem
      className="text-red-500"
      onSelect={(event) => {
        if (confirmingDelete !== conn.id) {
          event.preventDefault();
          setConfirmingDelete(conn.id);
          return;
        }
        setConfirmingDelete(null);
        void handleDeleteConnection(conn);
      }}
    >
      <Trash2 className="mr-2 h-3.5 w-3.5" />
      {confirmingDelete === conn.id
        ? t("remote.connConfirmDelete")
        : t("remote.treeDelete")}
    </ContextMenuItem>
  );

  const connectionRows = (
    <div className="space-y-0.5">
      {connections.length === 0 ? (
        <div className="px-2.5 py-1 text-[12px] text-text-secondary">
          {t("remote.noConnections")}
        </div>
      ) : (
        connections.map((conn) => (
          <ContextMenu
            key={conn.id}
            onOpenChange={(open) => {
              if (!open) setConfirmingDelete(null);
            }}
          >
            <ContextMenuTrigger asChild>
              <Button variant="ghost"
                type="button"
                disabled={connectingId === conn.id}
                onClick={() => void handleSelect(conn)}
                data-custom-contextmenu="1"
                className={`flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left transition-colors hover:bg-hover-bg disabled:opacity-60 ${
                  selected?.id === conn.id ? "bg-sidebar-highlight" : ""
                }`}
              >
                <Server className="h-3.5 w-3.5 shrink-0 text-text-secondary" />
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[12px] text-text-base">
                    {conn.name}
                  </span>
                  <span className="block truncate text-[10px] text-text-secondary">
                    {conn.username}@{conn.host}:{conn.port}
                  </span>
                </span>
                {connectingId === conn.id ? (
                  <Loader2 className="h-3 w-3 shrink-0 animate-spin text-text-secondary" />
                ) : (
                  <HoverInfo content={statusLabel(conn.status)}><span
                    className={`h-1.5 w-1.5 shrink-0 rounded-full ${statusDotClassName(conn.status)}`}

                  /></HoverInfo>
                )}
              </Button>
            </ContextMenuTrigger>
            <ContextMenuContent
              onCloseAutoFocus={(event) => event.preventDefault()}
            >
              <ContextMenuItem onSelect={() => startEdit(conn)}>
                <Pencil className="mr-2 h-3.5 w-3.5 text-text-secondary" />
                {t("remote.connEdit")}
              </ContextMenuItem>
              <ContextMenuItem onSelect={() => { setTrustConnection(conn); setManagerOpen(false); }}>
                {t("settings.connections.trustManager.title")}
              </ContextMenuItem>
              <ContextMenuSeparator />
              {deleteConnectionMenuItem(conn)}
            </ContextMenuContent>
          </ContextMenu>
        ))
      )}
    </div>
  );

  return (
    <aside className="remote-sidebar flex h-full w-full min-w-0 flex-col bg-sidebar-bg no-select pb-2">
      {confirmation.prompt}
      <SshHostTrustManager connection={trustConnection} onClose={() => setTrustConnection(null)} onChanged={() => {
        void loadConnections();
        if (selected && selected.id === trustConnection?.id) onSelect({ ...selected, status: "disconnected" });
      }} />
      <div className="px-3 pt-4 pb-3">
        <Button variant="ghost"
          type="button"
          onClick={onBack}
          className="flex items-center px-2 text-[13px] font-medium text-text-secondary transition-colors hover:text-text-base"
        >
          <ArrowLeft className="mr-2 h-4 w-4" />
          {t("remote.back")}
        </Button>
      </div>

      <div className="px-3 pb-2">
        <Button variant="ghost"
          type="button"
          onClick={() => {
            setManagerMode("list");
            setManagerOpen(true);
          }}
          className="flex w-full items-center gap-2 rounded-lg px-2.5 py-1.5 text-[13px] font-medium text-text-base transition-colors hover:bg-hover-bg"
        >
          <Server className="h-4 w-4 shrink-0 text-text-secondary" />
          <span className="min-w-0 flex-1 truncate text-left">
            {selected ? selected.name : t("remote.selectConnection")}
          </span>
          {connectingId !== null ? (
            <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin text-text-secondary" />
          ) : (
            <ChevronDown className="h-3.5 w-3.5 shrink-0 text-text-secondary" />
          )}
        </Button>
      </div>

      {selected?.status === "connected" && (
        <div className="min-h-0 flex-1 overflow-y-auto px-3 pb-2">
          <SshForwardPanel key={selected.id} connectionId={selected.id} />
        </div>
      )}

      {managerOpen && managerMode === "list" && (
        <SshDialog title={t("remote.selectConnection")} onClose={() => setManagerOpen(false)}>
          <div className="min-h-0 overflow-y-auto px-5 py-3">{connectionRows}</div>
          <DialogFooter className="flex-wrap justify-start border-t border-border-theme px-5 py-3">
            <Button onClick={() => { setForm(emptyForm); setManagerMode("create"); }}>
              <Plus size={15} aria-hidden="true" />
              {t("settings.connections.newSsh")}
            </Button>
            <Button variant="ghost" onClick={() => setManagerMode("import")}>
              {t("settings.connections.configImport.title")}
            </Button>
          </DialogFooter>
        </SshDialog>
      )}
      {managerOpen && (managerMode === "create" || managerMode === "edit") && (
        <SshConnectionDialog
          value={form}
          editing={managerMode === "edit"}
          onChange={(change) => setForm((previous) => ({ ...previous, ...change }))}
          onPickKeyFile={() => void handlePickKeyFile()}
          onPickCertificateFile={() => void handlePickCertificateFile()}
          onSave={handleSave}
          onClose={() => { setForm(emptyForm); setEditingConn(null); setManagerMode("list"); }}
        />
      )}
      {managerOpen && managerMode === "import" && (
        <SshImportDialog
          onApply={(value) => { setForm(value); setManagerMode("create"); }}
          onClose={() => setManagerMode("list")}
        />
      )}
    </aside>
  );
}
