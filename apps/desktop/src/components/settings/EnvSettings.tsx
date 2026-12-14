import { useEffect, useState } from "react";
import { NotebookText, Plus } from "lucide-react";
import { useTranslation } from "react-i18next";
import { getProjectEnvironment, saveProjectEnvironment } from "../../api";
import type { EnvironmentSnapshot, Project, ProjectEnvironment } from "../../types";
import { Breadcrumb } from "../shadcn/arc/breadcrumb";
import { Button } from "../shadcn/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogTitle } from "../shadcn/dialog";
import { HoverInfo } from "../ui/HoverInfo";
import { EnvironmentEditor } from "./EnvironmentEditor";
import type { SettingsCategoryProps } from "./settingsCategories";
import styles from "./EnvSettings.module.css";

const content = "mx-auto w-full max-w-[728px] pb-10";
const heading = "text-[26px] font-semibold leading-9 text-text-base";
const emptyScripts = { default: "", macos: "", linux: "", windows: "" };

export function EnvSettings({ projects = [], onAddProject }: SettingsCategoryProps) {
  const { t } = useTranslation();
  const [selection, setSelection] = useState<{ project: Project; edit: boolean }>();
  const [help, setHelp] = useState(false);

  if (selection) {
    return <ProjectPage key={selection.project.path} project={selection.project}
      initiallyEditing={selection.edit} onBack={() => setSelection(undefined)} />;
  }

  return <div className={styles.scroll}>
    <div className={content}>
      <h1 className={heading}>{t("settings.env.title")}</h1>
      <p className="mt-1 text-sm text-text-secondary">
        {t("settings.env.desc1")}{" "}
        <Button variant="ghost" className="h-auto p-0 text-sm text-blue-500 hover:bg-transparent hover:underline"
          onClick={() => setHelp(true)}>{t("settings.env.learnMore")}</Button>
      </p>
      <Dialog open={help} onOpenChange={setHelp}>
        <DialogContent aria-labelledby="env-help" className="max-w-md p-5">
          <DialogTitle id="env-help">{t("settings.env.localEnv")}</DialogTitle>
          <DialogDescription>{t("settings.env.help")}</DialogDescription>
          <DialogFooter className="px-0 pb-0">
            <Button size="sm" onClick={() => setHelp(false)}>{t("settings.env.close")}</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
      <div className="mt-10 flex items-center justify-between gap-3 border-b border-border-theme pb-3">
        <h2 className="text-sm font-medium">{t("settings.env.selectProject")}</h2>
        <Button className={styles.button} variant="secondary" onClick={onAddProject}>{t("settings.env.addProject")}</Button>
      </div>
      {!projects.length && <p className="py-8 text-center text-[13px] text-text-secondary">{t("settings.env.empty")}</p>}
      <ul className="space-y-2">
        {projects.map(project => {
          const label = t("settings.env.addTo", { project: project.name });
          return <li key={project.path} className="flex items-center gap-3 py-2">
            <Button variant="ghost" className="h-auto min-w-0 flex-1 shrink justify-start gap-3 px-0 py-2 text-left hover:bg-transparent"
              onClick={() => setSelection({ project, edit: false })}>
              <NotebookText size={16} className="shrink-0 text-text-secondary" />
              <span className="min-w-0">
                <span className="block truncate text-sm font-medium">{project.name}</span>
                <span className="mt-1 block truncate font-normal text-text-secondary">{project.path}</span>
              </span>
            </Button>
            <HoverInfo content={label} side="top">
              <Button variant="secondary" size="icon" className={styles.icon} aria-label={label}
                onClick={() => setSelection({ project, edit: true })}><Plus size={16} /></Button>
            </HoverInfo>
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
  const [snapshot, setSnapshot] = useState<EnvironmentSnapshot>();
  const [draft, setDraft] = useState<ProjectEnvironment>();
  const [editing, setEditing] = useState(initiallyEditing);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const [discardTo, setDiscardTo] = useState<"list" | "detail">();
  const [saved, setSaved] = useState(false);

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
    if (!snapshot || (!draft && value) || saving) return;
    setSaving(true);
    setError("");
    try {
      setSnapshot(await saveProjectEnvironment(project.path, snapshot.revision, current));
      setDraft(undefined);
      setEditing(false);
      setSaved(true);
    } catch (cause) {
      setError(String(cause));
    } finally {
      setSaving(false);
    }
  }

  return <div className="flex h-full min-h-0 flex-col">
    <div className="shrink-0 px-7 pt-4 pb-2">
      <Breadcrumb ariaLabel={t("settings.env.breadcrumb")} items={[
        { label: t("settings.env.title"), onClick: () => leave("list") },
        { label: project.name, onClick: () => leave("detail") },
        ...(editing ? [{ label: t("settings.env.edit") }] : []),
      ]} />
    </div>
    <div className={styles.scroll} key={editing ? "editor" : "detail"}>
      <div className={content}>
        <h1 className={heading}>{editing ? t("settings.env.editLocal") : project.name}</h1>
        {!snapshot && !error && <p role="status" className="mt-8 text-sm">{t("settings.env.loading")}</p>}
        {snapshot && (editing ? (
          <EnvironmentEditor value={current} onChange={setDraft} saving={saving} dirty={!!draft || !value} onSave={save} />
        ) : (
          <div className="mt-8 space-y-6 text-sm">
            <p className="break-all text-text-secondary">{project.path}</p>
            <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border-theme pt-4">
              <div className="min-w-0">
                <h2 className="font-medium">{t("settings.env.localEnv")}</h2>
                <p className="mt-1 break-all text-text-secondary">{value?.name ?? t("settings.env.noLocalEnv")}</p>
              </div>
              <Button className={styles.button} onClick={() => { setEditing(true); setSaved(false); }}>
                {t(value ? "settings.env.edit" : "settings.env.createLocalEnv")}
              </Button>
            </div>
            {saved && <p role="status" className="text-text-secondary">{t("settings.env.saved")}</p>}
          </div>
        ))}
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
