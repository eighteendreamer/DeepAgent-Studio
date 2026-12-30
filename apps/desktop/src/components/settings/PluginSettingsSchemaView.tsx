import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { readPluginSettingsPage, savePluginSettingsPage } from "../../api";
import { Button } from "../shadcn/button";
import { Input } from "../shadcn/input";
import { Label } from "../shadcn/label";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import { Switch } from "../shadcn/switch";

type FieldSchema = {
  type?: string;
  title?: string;
  description?: string;
  default?: unknown;
  enum?: unknown[];
  minimum?: number;
  maximum?: number;
  minLength?: number;
  maxLength?: number;
};

export function PluginSettingsSchemaView({
  page,
}: {
  page: { pluginId: string; contributionId: string; title: string };
}) {
  const { t } = useTranslation();
  const [values, setValues] = useState<Record<string, unknown>>({});
  const [schema, setSchema] = useState<Record<string, unknown>>({});
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [saved, setSaved] = useState(false);
  const fields = useMemo(() => {
    const properties = schema.properties;
    return properties && typeof properties === "object"
      ? Object.entries(properties as Record<string, FieldSchema>)
      : [];
  }, [schema]);

  useEffect(() => {
    let active = true;
    setLoading(true);
    setError(null);
    void readPluginSettingsPage(page.pluginId, page.contributionId)
      .then((result) => {
        if (active) {
          setSchema(result.schema);
          setValues(result.values);
        }
      })
      .catch((cause) => {
        if (active) setError(cause instanceof Error ? cause.message : String(cause));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => { active = false; };
  }, [page.pluginId, page.contributionId]);

  const update = (name: string, value: unknown) => {
    setValues((current) => ({ ...current, [name]: value }));
    setSaved(false);
  };

  const save = async () => {
    setSaving(true);
    setError(null);
    try {
      const result = await savePluginSettingsPage(page.pluginId, page.contributionId, values);
      setValues(result.values);
      setSaved(true);
    } catch (cause) {
      setError(cause instanceof Error ? cause.message : String(cause));
    } finally {
      setSaving(false);
    }
  };

  const title = typeof schema.title === "string" ? schema.title : page.title;
  const description = typeof schema.description === "string" ? schema.description : undefined;

  return (
    <div className="mx-auto w-full max-w-[700px] space-y-6">
      <header className="space-y-1">
        <h1 className="text-2xl font-bold text-text-base">{title}</h1>
        {description && <p className="text-[13px] text-text-secondary">{description}</p>}
      </header>
      {loading ? (
        <p className="text-[13px] text-text-secondary">{t("settings.pluginSettings.loading")}</p>
      ) : (
        <div className="space-y-6">
          {fields.map(([name, field]) => {
            const label = field.title ?? name;
            const value = values[name];
            const options = field.enum;
            return (
              <div key={name} className="space-y-1.5">
                <div className={field.type === "boolean" ? "flex min-h-7 items-center justify-between gap-2" : undefined}>
                  <div className="space-y-1">
                    <Label
                      htmlFor={`plugin-setting-${name}`}
                      className={field.type === "boolean"
                        ? "block text-sm leading-5 text-text-base"
                        : "block text-[13px] leading-[18px] text-text-base"}
                    >
                      {label}
                    </Label>
                    {field.description && <p className="text-[12px] text-text-tertiary">{field.description}</p>}
                  </div>
                  {field.type === "boolean" && (
                    <Switch
                      id={`plugin-setting-${name}`}
                      checked={value === true}
                      onCheckedChange={(checked) => update(name, checked)}
                    />
                  )}
                </div>
                {Array.isArray(options) && options.length > 0 ? (
                  <Select
                    value={JSON.stringify(value)}
                    onValueChange={(next) => update(name, JSON.parse(next) as unknown)}
                  >
                    <SelectTrigger className="border border-border-theme bg-bg-base text-sm focus-visible:border-text-secondary" id={`plugin-setting-${name}`}><SelectValue /></SelectTrigger>
                    <SelectContent>
                      {options.map((option) => (
                        <SelectItem key={JSON.stringify(option)} value={JSON.stringify(option)}>
                          {String(option)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                ) : field.type === "string" ? (
                  <Input
                    className="rounded-xl text-sm shadow-none"
                    id={`plugin-setting-${name}`}
                    value={typeof value === "string" ? value : ""}
                    minLength={field.minLength}
                    maxLength={field.maxLength}
                    onChange={(event) => update(name, event.target.value)}
                  />
                ) : (field.type === "number" || field.type === "integer") ? (
                  <Input
                    className="rounded-xl text-sm shadow-none"
                    id={`plugin-setting-${name}`}
                    type="number"
                    value={typeof value === "number" ? value : ""}
                    min={field.minimum}
                    max={field.maximum}
                    step={field.type === "integer" ? 1 : "any"}
                    onChange={(event) => update(name, event.target.value === "" ? null : Number(event.target.value))}
                  />
                ) : null}
              </div>
            );
          })}
          <div className="flex flex-wrap items-center gap-3 border-t border-border-theme pt-6">
            <Button onClick={() => void save()} disabled={saving || loading}>
              {saving ? t("settings.pluginSettings.saving") : t("settings.pluginSettings.save")}
            </Button>
            {saved && <span role="status" className="text-[12px] text-text-secondary">{t("settings.pluginSettings.saved")}</span>}
            {error && <span role="alert" className="text-[12px] text-red-500">{error}</span>}
          </div>
        </div>
      )}
    </div>
  );
}
