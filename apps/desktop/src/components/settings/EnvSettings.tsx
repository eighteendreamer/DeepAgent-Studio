import { useContext, useEffect, useId, useState } from "react";
import { ChevronRight, NotebookText, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { getProjectEnvironment, listProjectEnvironments, pickProjectFolder, saveProjectEnvironment } from "../../api";
import type { EnvironmentSnapshot, EnvironmentSummary, Project, ProjectEnvironment } from "../../types";
import { Breadcrumb } from "../shadcn/arc/breadcrumb";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from "../shadcn/dialog";
import { message } from "../message";
import { FolderTrustDialog } from "../TrustDialog";
import { SurfaceVisibility } from "../ui/SurfaceVisibility";
import { HoverInfo } from "../ui/HoverInfo";
import { EnvironmentDetails, EnvironmentEditor } from "./EnvironmentEditor";
import type { SettingsCategoryProps } from "./settingsCategories";
import styles from "./EnvSettings.module.css";

const content = "mx-auto w-full max-w-[840px] pb-10";
const heading = "text-[26px] font-semibold leading-9 text-text-base";
const emptyScripts = { default: "", macos: "", linux: "", windows: "" };

export function EnvSettings({ projects = [], onAddProject }: SettingsCategoryProps) {
  const { t } = useTranslation();
  const [selection, setSelection] = useState<{ path: string; edit: boolean }>();
  const selected = projects.find(p => p.path === selection?.path);
  const [picking, setPicking] = useState(false);
  const [pending, setPending] = useState<string>();
  const [help, setHelp] = useState(false);
  const [recent, setRecent] = useState<string[]>([]);
  const [summaries, setSummaries] = useState(new Map<string, EnvironmentSummary>());
  const visible = useContext(SurfaceVisibility);
  const listing = visible && !selected;
  useEffect(() => {
    if (!listing || !projects.length) return;
    let active = true;
    listProjectEnvironments().then(rows => {
      if (active) setSummaries(new Map(rows.map(row => [row.path, row])));
    }).catch(error => { if (active) message.error(String(error)); });
    return () => { active = false; };
  }, [listing, projects]);

  async function chooseFolder() {
    if (picking || pending || !onAddProject) return;
    setPicking(true);
    try {
      const path = await pickProjectFolder(t("settings.env.pickFolder"));
      if (path) setPending(path);
    } catch (error) {
      message.error(String(error));
    } finally {
      setPicking(false);
    }
  }

  if (selected && selection) {
    return <ProjectPage key={selected.path} project={selected}
      initiallyEditing={selection.edit} onBack={() => setSelection(undefined)} />;
  }

  const order = new Map(recent.map((path, index) => [path, index]));
  const ordered = [...projects].sort((a, b) => (order.get(a.path) ?? recent.length) - (order.get(b.path) ?? recent.length));
  return <div className={styles.scroll}>
    {pending && onAddProject && <FolderTrustDialog path={pending} onClose={() => setPending(undefined)}
      onTrusted={async path => {
        await onAddProject(path);
        setRecent(prev => [path, ...prev.filter(p => p !== path)]);
      }} />}
    <div className={content}>
      <header className="preference-heading-row">
        <div className="min-w-0 flex-1">
          <h1 className={heading}>{t("settings.env.title")}</h1>
          <p className="mt-1.5 text-sm text-text-secondary">{t("settings.env.desc1")}</p>
        </div>
        <Button variant="ghost" className="h-8 p-0 text-sm text-primary hover:bg-transparent hover:underline"
          onClick={() => setHelp(true)}>{t("settings.env.learnMore")}</Button>
        <Button className="rounded-full" disabled={!onAddProject || picking || !!pending}
          aria-busy={picking} onClick={chooseFolder}>{t("settings.env.addProject")}</Button>
      </header>
      <Dialog open={help} onOpenChange={setHelp}>
        <DialogContent aria-labelledby="env-help" className="max-w-md p-5">
          <DialogTitle id="env-help">{t("settings.env.localEnv")}</DialogTitle>
          <DialogDescription>{t("settings.env.help")}</DialogDescription>
          <DialogFooter className="px-0 pb-0">
            <Button size="sm" onClick={() => setHelp(false)}>{t("settings.env.close")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <h2 className="preference-heading mb-2.5 mt-5">{t("settings.env.selectProject")}</h2>
      {!projects.length && <p className="py-8 text-center text-[13px] text-text-secondary">{t("settings.env.empty")}</p>}
      <ul className={projects.length ? "preference-card" : ""} data-app-surface="card">
        {ordered.map(({ path, name }) => {
          const row = summaries.get(path);
          const label = t("settings.env.addTo", { project: name });
          return <li key={path}>
            <div className="flex min-h-14 items-center gap-3 py-2">
              <HoverInfo content={path}>
                <Button variant="ghost" className="h-auto min-w-0 flex-1 shrink justify-start gap-3 px-0 py-2 text-left hover:bg-transparent"
                  onClick={() => setSelection({ path, edit: false })}>
                  <NotebookText size={18} className="shrink-0 text-text-secondary" />
                  <span className="min-w-0">
                    <span className="block truncate text-sm font-medium">{name}</span>
                    {row?.owner && <span className="mt-1 block truncate font-normal text-text-secondary">{row.owner}</span>}
                  </span>
                </Button>
              </HoverInfo>
              <HoverInfo content={label} side="top">
                <Button variant="secondary" size="icon" className={styles.icon} aria-label={label}
                  onClick={() => setSelection({ path, edit: true })}><Plus size={16} /></Button>
              </HoverInfo>
            </div>
            {row?.error && <p role="alert" className="break-words text-xs text-red-500">{row.error}</p>}
            {row?.name && <div className="border-t border-border-theme">
              <Button variant="ghost" className="h-auto w-full justify-between py-3 pl-0 text-left"
                onClick={() => setSelection({ path, edit: false })}>
                <span className="min-w-0">
                  <span className="block truncate text-sm font-medium">{row.name}</span>
                  <span className="mt-1 block font-normal text-text-secondary">{row.legacy ? t("settings.env.legacy") : "environment.toml"}</span>
                </span>
                <ChevronRight size={16} className="shrink-0 text-text-secondary" />
              </Button>
            </div>}
          </li>;
        })}
      </ul>
    </div>
  </div>;
}

function ProjectPage({ project, initiallyEditing, onBack }: {
  project: Project;
  initiallyEditing: boolean;
  onBack: () => void;
}) {
  const { t } = useTranslation();
  const formId = useId();
  const [snapshot, setSnapshot] = useState<EnvironmentSnapshot>();
  const [draft, setDraft] = useState<ProjectEnvironment>();
  const [editing, setEditing] = useState(initiallyEditing);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [discardTo, setDiscardTo] = useState<"list" | "detail">();

  useEffect(() => {
    let active = true;
    getProjectEnvironment(project.path).then(result => {
      if (active) setSnapshot(result);
    }).catch(cause => { if (active) setError(String(cause)); });
    return () => { active = false; };
  }, [project.path]);

  function leave(target: "list" | "detail") {
    if (saving) return;
    if (draft) setDiscardTo(target);
    else navigate(target);
  }

  function navigate(target: "list" | "detail") {
    setDiscardTo(undefined);
    setDraft(undefined);
    setEditing(false);
    if (snapshot) setError("");
    if (target === "list") onBack();
  }

  const value = snapshot?.value;
  const current = draft ?? value ?? { name: project.name, setup: emptyScripts, cleanup: emptyScripts, actions: [] };
  async function save() {
    if (!snapshot || (!draft && value && !snapshot.legacy) || saving) return;
    setSaving(true);
    setError("");
    try {
      setSnapshot(await saveProjectEnvironment(project.path, snapshot.revision, current));
      setDraft(undefined);
      setEditing(false);
      message.success(t("settings.env.saved"));
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  }

  return <div className="flex h-full min-h-0 flex-col">
    <div className={styles.scroll} key={editing ? "editor" : "detail"}>
      <div className={content}>
        <div className="mb-4">
          <Breadcrumb ariaLabel={t("settings.env.breadcrumb")} items={[
            { label: t("settings.env.title"), onClick: () => leave("list") },
            { label: project.name, onClick: () => leave("detail") },
            ...(editing ? [{ label: t("settings.env.edit") }] : []),
          ]} />
        </div>
        <div className="flex items-center justify-between gap-3">
          <h1 className={`${heading} min-w-0 break-words`}>{editing ? t("settings.env.editLocal") : value?.name ?? project.name}</h1>
          {snapshot && editing && <Button form={formId} type="submit" className={styles.button} disabled={saving || (!draft && !!value && !snapshot.legacy)}>
            {t(saving ? "settings.env.saving" : "settings.env.save")}
          </Button>}
          {snapshot && !editing && <Button className={styles.button} variant="secondary" onClick={() => setEditing(true)}>
            {t(value ? "settings.env.edit" : "settings.env.createLocalEnv")}
          </Button>}
        </div>
        {!snapshot && !error && <p role="status" className="mt-8 text-sm">{t("settings.env.loading")}</p>}
        {snapshot?.legacy && <p className="mt-3 text-sm text-text-secondary">{t("settings.env.migrate")}</p>}
        {snapshot && (editing ? (
          <EnvironmentEditor formId={formId} value={current} onChange={setDraft} saving={saving} onSave={save} />
        ) : value ? <EnvironmentDetails value={value} />
          : <p className="mt-8 text-sm text-text-secondary">{t("settings.env.noLocalEnv")}</p>)}
        {error && <p role="alert" className="mt-3 break-words text-sm text-red-500">{error}</p>}
      </div>
    </div>
    <Dialog open={!!discardTo} onOpenChange={open => { if (!open) setDiscardTo(undefined); }}>
      <DialogContent aria-labelledby="env-discard" className="max-w-sm p-5">
        <DialogTitle id="env-discard">{t("settings.env.discardTitle")}</DialogTitle>
        <DialogFooter className="px-0 pb-0">
          <Button variant="secondary" onClick={() => setDiscardTo(undefined)}>{t("settings.env.keep")}</Button>
          <Button variant="destructive" onClick={() => discardTo && navigate(discardTo)}>{t("settings.env.discard")}</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  </div>;
}
