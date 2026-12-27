import { Bug, Check, FlaskConical, Play, Settings, Trash2 } from "lucide-react";
import { useTranslation } from "react-i18next";
import type { EnvironmentAction, EnvironmentScripts, ProjectEnvironment } from "../../types";
import { message } from "../message";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import { Button } from "../shadcn/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuTrigger } from "../shadcn/dropdown-menu";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Textarea } from "../shadcn/textarea";
import { NumberedTextarea } from "./NumberedTextarea";
import styles from "./EnvSettings.module.css";

const platforms = { macos: "macOS", linux: "Linux", windows: "Windows" };
const icons = { tool: Settings, run: Play, debug: Bug, test: FlaskConical };
const variables = { source: "CODEX_SOURCE_TREE_PATH", worktree: "CODEX_WORKTREE_PATH" };
const examples = {
  setup: 'cd "$CODEX_WORKTREE_PATH"\npip install -r requirements.txt\nnpm install\n./run/setup.sh',
  cleanup: "docker compose down --remove-orphans\nrm -rf .cache/tmp",
};

function VariablesMenu() {
  const { t } = useTranslation();
  async function copy(variable: string) {
    try {
      await navigator.clipboard.writeText(variable);
      message.success(t("settings.env.copied"));
    } catch (error) {
      message.error(String(error));
    }
  }
  return <DropdownMenu>
    <DropdownMenuTrigger asChild>
      <Button className={styles.button} variant="secondary">{t("settings.env.variables")}</Button>
    </DropdownMenuTrigger>
    <DropdownMenuContent motionTone="compact" align="end" sideOffset={4} className="w-80 max-w-[calc(100vw-2rem)] p-1">
      <DropdownMenuLabel className="px-2 py-1 text-[13px] text-text-base">{t("settings.env.variablesTitle")}</DropdownMenuLabel>
      {Object.entries(variables).map(([key, variable]) => (
        <DropdownMenuItem key={key} onSelect={() => void copy(variable)}
          className="group flex-col items-stretch gap-1 p-2 focus:bg-transparent data-[highlighted]:bg-transparent">
          <span className="text-xs text-text-secondary">{t(`settings.env.${key}`)}</span>
          <code className="rounded-lg bg-hover-bg px-2 py-1.5 text-xs group-focus-visible:underline">{variable}</code>
        </DropdownMenuItem>
      ))}
    </DropdownMenuContent>
  </DropdownMenu>;
}

function ScriptFields({ kind, scripts, onChange }: {
  kind: "setup" | "cleanup";
  scripts: EnvironmentScripts;
  onChange?: (scripts: EnvironmentScripts) => void;
}) {
  const { t } = useTranslation();
  const title = t(`settings.env.${kind}Script`);
  const labels = { default: t("settings.env.default"), ...platforms };
  const keys = Object.keys(labels) as (keyof EnvironmentScripts)[];
  const configured = keys.filter(key => scripts[key].trim());
  return <section data-env-script={kind} className="rounded-[24px] border border-border-theme p-4 sm:p-5">
    <div className="flex items-center justify-between gap-3 pb-3">
      <div>
        <h2 className="text-[15px] font-medium">{title}</h2>
        <p className="mt-1 text-[13px] text-text-secondary">{t(`settings.env.${kind}ScriptDesc`)}</p>
      </div>
      {kind === "setup" && <VariablesMenu />}
    </div>
    {onChange ? <Tabs defaultValue="default">
      <TabsList aria-label={title}>
        {keys.map(key => <TabsTrigger key={key} value={key}>{labels[key]}</TabsTrigger>)}
      </TabsList>
      {keys.map(key => <TabsContent key={key} value={key}>
        <NumberedTextarea variant="script" aria-label={`${title} · ${labels[key]}`} className={styles.script}
          spellCheck={false} placeholder={examples[kind]} value={scripts[key]}
          onChange={event => onChange({ ...scripts, [key]: event.target.value })} />
      </TabsContent>)}
    </Tabs> : <div className="space-y-3">
      {configured.length ? configured.map(key => (
        <div key={key} className="flex min-h-[52px] items-center gap-3 rounded-xl bg-ui-tint p-3">
          <span className="shrink-0 rounded-lg bg-hover-bg px-2 py-1 text-xs">{labels[key]}</span>
          <pre className="min-w-0 overflow-auto text-[13px]">{scripts[key]}</pre>
        </div>
      )) : <p className="rounded-2xl bg-hover-bg px-4 py-2 text-[13px]">{t("settings.env.noScript")}</p>}
    </div>}
  </section>;
}

export function EnvironmentDetails({ value }: { value: ProjectEnvironment }) {
  const { t } = useTranslation();
  return <div className="mt-5 space-y-5">
    <ScriptFields kind="setup" scripts={value.setup} />
    <ScriptFields kind="cleanup" scripts={value.cleanup} />
    <section>
      <div className="pb-2">
        <h2 className="preference-heading">{t("settings.env.actions")}</h2>
      </div>
      {!value.actions.length && <p className="py-7 text-center text-[13px] text-text-secondary">{t("settings.env.addActionDesc")}</p>}
      {value.actions.map(action => {
        const Icon = icons[action.icon];
        return <div key={action.id} className="mb-3 flex items-center gap-3 rounded-[24px] border border-border-theme p-5 text-sm">
          <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-ui-tint"><Icon size={16} /></span>
          <div className="min-w-0">
            <span className="break-all font-medium">{action.name}</span>
            <pre className="mt-1 overflow-auto text-[13px] text-text-secondary">{action.script}</pre>
          </div>
          <span className="ml-auto shrink-0 rounded-xl bg-ui-tint px-2 py-1 text-xs">
            {action.platform === "all" ? t("settings.env.all") : platforms[action.platform]}
          </span>
        </div>;
      })}
      <p className="mt-4 text-[13px] text-text-secondary">{t("settings.env.actionsDesc")}</p>
    </section>
  </div>;
}

function ActionFields({ action, onChange, onDelete }: {
  action: EnvironmentAction;
  onChange: (action: EnvironmentAction) => void;
  onDelete: () => void;
}) {
  const { t } = useTranslation();
  const Icon = icons[action.icon];
  const id = `env-action-${action.id}`;
  return <div className="mt-3 space-y-3 rounded-[24px] border border-border-theme p-5">
    <div>
      <Label htmlFor={id}>{t("settings.env.name")}</Label>
      <div className="mt-1.5 flex items-center gap-2">
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button size="icon" variant="secondary" className={styles.icon} aria-label={t("settings.env.icon")}>
              <Icon size={17} />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent motionTone="compact" align="start" sideOffset={4} className={styles.menu}>
            {(Object.keys(icons) as EnvironmentAction["icon"][]).map(icon => {
              const Option = icons[icon];
              return <DropdownMenuItem key={icon} role="menuitemradio" aria-checked={action.icon === icon}
                onSelect={() => onChange({ ...action, icon })}>
                <Option size={16} />{t(`settings.env.icons.${icon}`)}
                {action.icon === icon && <Check size={16} className="ml-auto" />}
              </DropdownMenuItem>;
            })}
          </DropdownMenuContent>
        </DropdownMenu>
        <Input id={id} required className="h-9 min-w-0 shadow-none" value={action.name}
          onChange={event => onChange({ ...action, name: event.target.value })} />
      </div>
    </div>
    <div>
      <Label htmlFor={id + "-script"}>{t("settings.env.actionScript")}</Label>
      <Textarea id={id + "-script"} className={styles.script} rows={4} placeholder="npm run dev"
        required spellCheck={false} value={action.script} onChange={event => onChange({ ...action, script: event.target.value })} />
    </div>
    <div className="flex items-end justify-between gap-2">
      <div className="min-w-0">
        <p className="mb-1 text-xs text-text-secondary">{t("settings.env.platform")}</p>
        <Tabs data-variant="plain" value={action.platform}
          onValueChange={platform => onChange({ ...action, platform: platform as EnvironmentAction["platform"] })}>
          <TabsList aria-label={t("settings.env.platform")}>
            <TabsTrigger value="all">{t("settings.env.all")}</TabsTrigger>
            {Object.entries(platforms).map(([key, label]) => <TabsTrigger key={key} value={key}>{label}</TabsTrigger>)}
          </TabsList>
        </Tabs>
      </div>
      <Button variant="ghost" size="icon" className="hover:text-red-500" onClick={onDelete}
        aria-label={t("settings.env.deleteAction")}><Trash2 size={16} /></Button>
    </div>
  </div>;
}

export function EnvironmentEditor({ value, saving, formId, onChange, onSave }: {
  value: ProjectEnvironment;
  saving: boolean;
  formId: string;
  onChange: (value: ProjectEnvironment) => void;
  onSave: () => void;
}) {
  const { t } = useTranslation();
  function addAction() {
    const next: EnvironmentAction = { id: crypto.randomUUID(), name: "", script: "", icon: "tool", platform: "all" };
    onChange({ ...value, actions: [...value.actions, next] });
    requestAnimationFrame(() => document.getElementById(`env-action-${next.id}`)?.focus());
  }

  return <form id={formId} onSubmit={event => { event.preventDefault(); onSave(); }}>
    <fieldset disabled={saving} className="mt-5 min-w-0 space-y-5">
      <div>
        <Label htmlFor="environment-name" className="text-[13px] text-text-base">{t("settings.env.name")}</Label>
        <Input id="environment-name" required className="mt-2 h-10 shadow-none" value={value.name}
          onChange={event => onChange({ ...value, name: event.target.value })} />
      </div>
      <ScriptFields kind="setup" scripts={value.setup} onChange={setup => onChange({ ...value, setup })} />
      <ScriptFields kind="cleanup" scripts={value.cleanup} onChange={cleanup => onChange({ ...value, cleanup })} />
      <section>
        <div className="flex items-center justify-between gap-2">
          <h2 className="text-sm font-medium">{t("settings.env.actions")}</h2>
          <Button className={styles.button} variant="secondary" disabled={value.actions.length >= 64}
            onClick={addAction}>{t("settings.env.addAction")}</Button>
        </div>
        <p className="mt-1 text-[13px] text-text-secondary">{t("settings.env.actionsDesc")}</p>
        {!value.actions.length && <p className="py-7 text-center text-[13px] text-text-secondary">{t("settings.env.addActionDesc")}</p>}
        {value.actions.map(action => <ActionFields key={action.id} action={action}
          onChange={updated => onChange({ ...value, actions: value.actions.map(item => item.id === action.id ? updated : item) })}
          onDelete={() => onChange({ ...value, actions: value.actions.filter(item => item.id !== action.id) })} />)}
      </section>
      <div className="flex items-center justify-between gap-4">
        <span className="text-xs text-text-secondary">{t("settings.env.fileNotice")}</span>
      </div>
    </fieldset>
  </form>;
}
