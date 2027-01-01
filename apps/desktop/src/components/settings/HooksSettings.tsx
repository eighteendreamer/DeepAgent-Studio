import { CircleCheck, FileJson, Info } from "lucide-react";
import { HoverInfo } from "../ui/HoverInfo";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  getHooksJson,
  listEffectiveHooks,
  setHooksJson,
  testHookCommand,
  type EffectiveHookGroup,
  type TestHookCommandResult,
} from "../../api";

const PLACEHOLDER = `{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          { "type": "command", "command": "python3 validate.py", "timeout": 10 }
        ]
      }
    ]
  }
}`;

type HookAction = {
  type?: string;
  command?: string;
  prompt?: string;
  model?: string;
  agent?: string;
  arguments?: Record<string, unknown>;
  url?: string;
  timeout?: number;
  shell?: string;
  env?: Record<string, string>;
};

type HookGroup = {
  matcher?: string;
  hooks?: HookAction[];
};

type HookListItem = {
  source?: string;
  event: string;
  matcher?: string;
  actions: HookAction[];
};

type TestHookTarget = {
  event: string;
  matcher?: string;
  action: HookAction & { command: string };
};

type ParsedHooks =
  | { valid: true; items: HookListItem[]; actionCount: number }
  | { valid: false; items: HookListItem[]; actionCount: null; error: string };

function parseHookItems(json: string): ParsedHooks {
  if (json.trim() === "") {
    return { valid: true, items: [], actionCount: 0 };
  }

  try {
    const parsed = JSON.parse(json) as {
      hooks?: Record<string, HookGroup[]>;
    };
    const items: HookListItem[] = [];

    for (const [event, groups] of Object.entries(parsed.hooks ?? {})) {
      if (!Array.isArray(groups)) continue;
      for (const group of groups) {
        const actions = Array.isArray(group.hooks) ? group.hooks : [];
        items.push({
          event,
          matcher: typeof group.matcher === "string" ? group.matcher : undefined,
          actions,
        });
      }
    }

    return {
      valid: true,
      items,
      actionCount: items.reduce((sum, item) => sum + item.actions.length, 0),
    };
  } catch (error) {
    return {
      valid: false,
      items: [],
      actionCount: null,
      error: error instanceof Error ? error.message : String(error),
    };
  }
}

type HooksDoc = { hooks?: Record<string, HookGroup[]> };

function safeParseDoc(json: string): HooksDoc {
  if (json.trim() === "") return { hooks: {} };
  try {
    const parsed = JSON.parse(json) as HooksDoc;
    return parsed && typeof parsed === "object" ? parsed : { hooks: {} };
  } catch {
    return { hooks: {} };
  }
}

/** Append every group from `incoming` into `base`, per event (add-only save). */
function mergeHooksJson(baseJson: string, incomingJson: string): string {
  const base = safeParseDoc(baseJson);
  const incoming = safeParseDoc(incomingJson);
  const merged: Record<string, HookGroup[]> = { ...(base.hooks ?? {}) };
  for (const [event, groups] of Object.entries(incoming.hooks ?? {})) {
    if (!Array.isArray(groups)) continue;
    merged[event] = [...(merged[event] ?? []), ...groups];
  }
  return JSON.stringify({ hooks: merged }, null, 2);
}

/** Remove the group at `groupIndex` within `event` from the persisted doc. */
function removeHookGroup(baseJson: string, event: string, groupIndex: number): string {
  const base = safeParseDoc(baseJson);
  const hooks: Record<string, HookGroup[]> = { ...(base.hooks ?? {}) };
  const groups = Array.isArray(hooks[event]) ? [...hooks[event]] : [];
  groups.splice(groupIndex, 1);
  if (groups.length === 0) {
    delete hooks[event];
  } else {
    hooks[event] = groups;
  }
  return JSON.stringify({ hooks }, null, 2);
}

/** Parse persisted hooks into list items carrying their (event, groupIndex)
 * so the saved-hooks list can delete a specific group. */
function userItemsFromJson(json: string): (HookListItem & { groupIndex: number })[] {
  const doc = safeParseDoc(json);
  const items: (HookListItem & { groupIndex: number })[] = [];
  for (const [event, groups] of Object.entries(doc.hooks ?? {})) {
    if (!Array.isArray(groups)) continue;
    groups.forEach((group, groupIndex) => {
      items.push({
        source: "user",
        event,
        matcher: typeof group.matcher === "string" ? group.matcher : undefined,
        actions: Array.isArray(group.hooks) ? group.hooks : [],
        groupIndex,
      });
    });
  }
  return items;
}

function primaryCommand(actions: HookAction[]): string {
  const firstCommand = actions.find((action) => action.command?.trim())?.command?.trim();
  if (firstCommand) return firstCommand;
  const firstUrl = actions.find((action) => action.url?.trim())?.url?.trim();
  if (firstUrl) return firstUrl;
  const firstPrompt = actions.find((action) => action.prompt?.trim())?.prompt?.trim();
  if (firstPrompt) return firstPrompt;
  return actions.length > 0 ? `${actions[0]?.type ?? "command"} action` : "no action";
}

function findFirstCommandHook(items: HookListItem[]): TestHookTarget | null {
  for (const item of items) {
    for (const action of item.actions) {
      const command = action.command?.trim();
      if (command && (action.type ?? "command") === "command") {
        return {
          event: item.event,
          matcher: item.matcher,
          action: { ...action, type: action.type ?? "command", command },
        };
      }
    }
  }
  return null;
}

function compactText(value: string, max = 180): string {
  const singleLine = value.replace(/\s+/g, " ").trim();
  return singleLine.length > max ? `${singleLine.slice(0, max - 1)}...` : singleLine;
}

function testResultText(result: TestHookCommandResult, t: (key: string, options?: Record<string, unknown>) => string): string {
  const detail = compactText(result.stderr || result.stdout || result.outcome);
  return `${t("settings.hooks.testResult", {
    outcome: result.outcome,
    exitCode: result.exit_code,
    duration: result.duration_ms,
  })}${
    detail ? ` · ${detail}` : ""
  }`;
}

function sourceLabel(source: string | undefined, t: (key: string) => string): string {
  if (source === "user") return t("settings.hooks.sources.user");
  if (source === "project") return t("settings.hooks.sources.project");
  if (source === "plugin") return t("settings.hooks.sources.plugin");
  if (source === "builtin") return t("settings.hooks.sources.builtin");
  return source ?? "";
}

function effectiveToListItem(group: EffectiveHookGroup): HookListItem {
  return {
    source: group.source,
    event: group.event,
    matcher: group.matcher ?? undefined,
    actions: group.actions.map((action) => ({
      type: action.action_type,
      command: action.command,
      prompt: action.prompt,
      model: action.model ?? undefined,
      agent: action.agent ?? undefined,
      arguments: action.arguments ?? undefined,
      url: action.url,
      timeout: action.timeout ?? undefined,
      shell: action.shell,
    })),
  };
}

function HookList({
  items,
  onDelete,
  t,
}: {
  items: (HookListItem & { groupIndex?: number })[];
  onDelete?: (item: HookListItem & { groupIndex?: number }) => void;
  t: (key: string, options?: Record<string, unknown>) => string;
}) {
  if (items.length === 0) {
    return <div className="py-2 text-[12px] text-text-secondary">{t("settings.hooks.empty")}</div>;
  }

  return (
    <ul data-app-surface="card" className="divide-y divide-border-theme border-y border-border-theme">
      {items.map((item, index) => (
        <li
          key={`${item.event}-${item.matcher ?? "all"}-${index}`}
          className="grid min-w-0 grid-cols-[minmax(150px,220px)_minmax(0,1fr)_auto] items-center gap-3 py-2.5 max-[900px]:grid-cols-[minmax(125px,180px)_minmax(0,1fr)_auto] max-[720px]:grid-cols-[minmax(110px,145px)_minmax(0,1fr)_auto] max-[560px]:gap-2"
        >
          <div className="flex min-w-0 items-center gap-2">
            <span className="truncate font-mono text-[12px] font-medium text-text-base">
              {item.event}
            </span>
            {item.matcher && (
              <span className="min-w-0 truncate font-mono text-[11px] text-text-secondary">
                {item.matcher}
              </span>
            )}
          </div>
          <HoverInfo content={primaryCommand(item.actions)}>
            <span className="min-w-0 truncate font-mono text-[12px] text-text-secondary">
              {primaryCommand(item.actions)}
            </span>
          </HoverInfo>
          <div className="flex min-w-0 shrink-0 items-center gap-2 max-[560px]:gap-1.5">
            {item.source && (
              <span className={`shrink-0 rounded-full border px-2 py-0.5 text-[10px] ${
                item.source === "builtin"
                  ? "border-emerald-200 bg-emerald-50 text-emerald-700"
                  : item.source === "plugin"
                    ? "border-violet-200 bg-violet-50 text-violet-700"
                    : "border-border-theme text-text-secondary"
              }`}>
                {sourceLabel(item.source, t)}
              </span>
            )}
            <span className="shrink-0 text-[10px] text-text-secondary">
              {t("settings.hooks.actionCount", { count: item.actions.length })}
            </span>
            {onDelete && item.source === "user" && (
              <HoverInfo content={t("settings.hooks.delete")}><button
                type="button"
                onClick={() => onDelete(item)}
                className="rounded-md border border-border-theme px-2 py-0.5 text-[10px] text-text-secondary transition-colors hover:border-red-400 hover:text-red-500"

              >
                {t("settings.hooks.delete")}
              </button></HoverInfo>
            )}
          </div>
        </li>
      ))}
    </ul>
  );
}

export function HooksSettings() {
  const { t } = useTranslation();
  // The textarea is an ADD-only tool: it starts empty, and clicking Save
  // appends its groups to the persisted set then clears it. Managing (viewing
  // / deleting) saved hooks happens in the list below, not by editing this
  // box. `savedJson` is the persisted hooks.json (DB-backed) that drives the
  // saved list and is the merge base on save.
  const [value, setValue] = useState("");
  const [savedJson, setSavedJson] = useState("");
  const [loaded, setLoaded] = useState(false);
  const [status, setStatus] = useState<"idle" | "saved" | "error">("idle");
  const [errorMsg, setErrorMsg] = useState("");
  const [managedItems, setManagedItems] = useState<HookListItem[]>([]);
  const [effectiveErrors, setEffectiveErrors] = useState<string[]>([]);
  const [testStatus, setTestStatus] = useState<"idle" | "running" | "done" | "error">("idle");
  const [testResult, setTestResult] = useState<TestHookCommandResult | null>(null);
  const [testError, setTestError] = useState("");

  const refreshEffectiveHooks = async () => {
    try {
      const effective = await listEffectiveHooks();
      setManagedItems([
        ...effective.project_hooks,
        ...effective.plugin_hooks,
        ...effective.builtin_hooks,
      ].map(effectiveToListItem));
      setEffectiveErrors(effective.errors);
    } catch (error) {
      setEffectiveErrors([String(error)]);
    }
  };

  useEffect(() => {
    Promise.all([getHooksJson(), listEffectiveHooks()])
      .then(([j, effective]) => {
        // Persisted hooks drive the saved list; the add box stays empty.
        setSavedJson(j);
        setManagedItems([
          ...effective.project_hooks,
          ...effective.plugin_hooks,
          ...effective.builtin_hooks,
        ].map(effectiveToListItem));
        setEffectiveErrors(effective.errors);
        setLoaded(true);
      })
      .catch(() => setLoaded(true));
  }, []);

  const parsedHooks = useMemo(() => parseHookItems(value), [value]);
  const valid = parsedHooks.valid;
  const hasInput = value.trim() !== "";
  const userItems = useMemo(() => userItemsFromJson(savedJson), [savedJson]);
  const displayedItems = useMemo(() => [...userItems, ...managedItems], [userItems, managedItems]);
  const sourceCounts = useMemo(() => displayedItems.reduce<Record<string, number>>((counts, item) => {
    const source = item.source ?? "user";
    counts[source] = (counts[source] ?? 0) + 1;
    return counts;
  }, {}), [displayedItems]);
  const testTarget = useMemo(
    () => (parsedHooks.valid ? findFirstCommandHook(parsedHooks.items) : null),
    [parsedHooks],
  );

  const save = async () => {
    try {
      // Add-only: merge the input's groups into the persisted set, persist the
      // merged JSON, then clear the box so it is ready for the next addition.
      const merged = mergeHooksJson(savedJson, value);
      await setHooksJson(merged);
      setSavedJson(merged);
      setValue("");
      setStatus("saved");
      setErrorMsg("");
      await refreshEffectiveHooks();
      setTimeout(() => setStatus("idle"), 1800);
    } catch (e) {
      setStatus("error");
      setErrorMsg(String(e));
    }
  };

  const deleteHook = async (item: HookListItem & { groupIndex?: number }) => {
    if (item.source !== "user" || item.groupIndex === undefined) return;
    try {
      const next = removeHookGroup(savedJson, item.event, item.groupIndex);
      await setHooksJson(next);
      setSavedJson(next);
      setStatus("saved");
      setErrorMsg("");
      await refreshEffectiveHooks();
      setTimeout(() => setStatus("idle"), 1800);
    } catch (e) {
      setStatus("error");
      setErrorMsg(String(e));
    }
  };

  const format = () => {
    try {
      setValue(JSON.stringify(JSON.parse(value), null, 2));
      setStatus("idle");
      setTestStatus("idle");
      setTestResult(null);
      setTestError("");
    } catch {
      setStatus("error");
      setErrorMsg(t("settings.hooks.invalidJson"));
    }
  };

  const testFirst = async () => {
    if (!testTarget) {
      setTestStatus("error");
      setTestError(t("settings.hooks.noCommandHook"));
      setTestResult(null);
      return;
    }

    try {
      setTestStatus("running");
      setTestError("");
      const result = await testHookCommand({
        event: testTarget.event,
        matcher: testTarget.matcher ?? null,
        action: {
          type: testTarget.action.type ?? "command",
          command: testTarget.action.command,
          timeout: testTarget.action.timeout ?? null,
          shell: testTarget.action.shell ?? "auto",
          env: testTarget.action.env ?? {},
        },
      });
      setTestResult(result);
      setTestStatus("done");
    } catch (error) {
      setTestStatus("error");
      setTestError(String(error));
      setTestResult(null);
    }
  };

  return (
    <>
      <div className="mb-8 max-w-[1000px]">
        <h1 className="mb-1 text-2xl font-semibold text-text-base">
          {t("settings.hooks.title")}
        </h1>
        <div className="flex items-center justify-between text-[13px] text-text-secondary">
          <div>
            {t("settings.hooks.desc")}
          </div>
        </div>
      </div>

      <div className="rounded-xl border border-border-theme p-5">
        <div className="preference-heading-row mb-[18px]">
          <div className="flex items-center gap-3 font-mono text-base font-semibold text-text-base">
            <FileJson size={18} aria-hidden />
            {t("settings.hooks.editorTitle")}
          </div>
          <div className="flex items-center gap-2">
            <HoverInfo content={testTarget ? primaryCommand([testTarget.action]) : t("settings.hooks.noCommandHook")}><button
              onClick={testFirst}
              disabled={!valid || !testTarget || testStatus === "running"}
              className="preference-action disabled:opacity-40"

            >
              {testStatus === "running" ? t("settings.hooks.testing") : t("settings.hooks.testFirst")}
            </button></HoverInfo>
            <button
              onClick={format}
              className="preference-action"
            >
              {t("settings.hooks.format")}
            </button>
            <HoverInfo content={hasInput ? undefined : t("settings.hooks.addOnlyHint")}><button
              onClick={save}
              disabled={!valid || !loaded || !hasInput}
              className="ui-button-sm bg-primary px-3 h-8 text-sm text-white transition-opacity hover:opacity-90 disabled:opacity-40"

            >
              {t("settings.hooks.save")}
            </button></HoverInfo>
          </div>
        </div>

        <textarea
          value={value}
          onChange={(e) => {
            setValue(e.target.value);
            setStatus("idle");
            setTestStatus("idle");
            setTestResult(null);
            setTestError("");
          }}
          spellCheck={false}
          aria-label={t("settings.hooks.editorTitle")}
          rows={12}
          placeholder={PLACEHOLDER}
          className={`hooks-editor block w-full resize-y rounded-[14px] border bg-hover-bg p-4 font-mono text-[13px] leading-[21px] text-text-base outline-none transition-colors ${
            valid
              ? "border-border-theme focus:border-text-secondary"
              : "border-red-400 focus:border-red-500"
          }`}
        />

        <div className="mt-[18px] flex items-center justify-between text-[13px] leading-[18px]">
          <div className="text-text-secondary">
            {valid ? (
              <span className="flex items-center gap-1.5">
                <CircleCheck className="size-4 shrink-0 text-green-500" />
                {t("settings.hooks.actionsRegistered", {
                  count: parsedHooks.actionCount ?? 0,
                })}
              </span>
            ) : (
              <span className="flex items-center gap-1.5 text-red-500">
                <Info className="size-4 shrink-0" />
                {t("settings.hooks.invalidJson")}
              </span>
            )}
          </div>
          {status === "saved" && (
            <span className="flex items-center gap-1.5 text-green-600">
              <CircleCheck className="size-4 shrink-0" />
              {t("settings.hooks.saved")}
            </span>
          )}
          {status === "error" && errorMsg && (
            <HoverInfo content={errorMsg}><span className="max-w-[360px] truncate text-red-500" >
              {errorMsg}
            </span></HoverInfo>
          )}
        </div>

        {(testResult || testError) && (
          <HoverInfo content={testError || (testResult ? testResultText(testResult, t) : undefined)}><div
            className={`mt-2 truncate text-[12px] ${
              testStatus === "error"
                ? "text-red-500"
                : testResult?.outcome === "blocked"
                  ? "text-amber-600"
                  : "text-text-secondary"
            }`}

          >
            {testError || (testResult ? testResultText(testResult, t) : "")}
          </div></HoverInfo>
        )}
      </div>

      <div className="mt-5 max-w-[1000px]">
        <div className="mb-2 flex items-center justify-between">
          <h2 className="preference-heading">{t("settings.hooks.configured")}</h2>
          <div className="flex items-center gap-2 text-[11px] text-text-secondary">
            {(["user", "project", "plugin", "builtin"] as const).map((source) => sourceCounts[source] ? (
              <span key={source}>{sourceLabel(source, t)} {sourceCounts[source]}</span>
            ) : null)}
          </div>
        </div>
        <HookList items={displayedItems} onDelete={deleteHook} t={t} />
        {effectiveErrors.length > 0 && (
          <div className="mt-2 space-y-1 text-[12px] text-red-500">
            {effectiveErrors.map((error, index) => (
              <div key={`${error}-${index}`}>{error}</div>
            ))}
          </div>
        )}
      </div>
    </>
  );
}
