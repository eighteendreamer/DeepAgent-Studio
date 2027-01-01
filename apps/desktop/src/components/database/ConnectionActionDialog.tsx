import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Dialog, DialogContent } from "../arc/dialog/dialog";
import { Input } from "../shadcn/arc/input";
import { Button } from "../shadcn/arc/button";
import { catalog } from "./catalog";
import { address, type Connection } from "./connections";

export type DialogAction = "view" | "delete" | "query" | "createDb";

export function ConnectionActionDialog({ action, connection, onClose, onConfirm }: {
  action: DialogAction; connection: Connection; onClose: () => void; onConfirm: (value: string) => void;
}) {
  const { t } = useTranslation();
  const [value, setValue] = useState(action === "query" ? connection.options.query ?? "" : "");
  const c = connection;
  const remove = action === "delete";
  const duplicate = action === "createDb" && value.trim() && (c.database === value.trim() || c.previewDatabases?.includes(value.trim()));
  return <Dialog open onOpenChange={open => { if (!open) onClose(); }}>
    <DialogContent title={t("database." + action)}>
      <form className="grid gap-4 text-sm" onSubmit={event => { event.preventDefault(); if (!duplicate) onConfirm(value.trim()); }}>
        {remove && <p className="break-words">{t("database.deleteHint", { name: c.name })}</p>}
        {action === "view" && <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-3">
          {Object.entries({ name: c.name, engine: catalog[c.engine].name, host: address(c), db: c.database, username: c.username, note: c.options.note })
            .map(([key, field]) => field && <div className="contents" key={key}>
              <dt className="text-text-secondary">{t("database." + key)}</dt><dd className="break-words">{field}</dd>
            </div>)}
        </dl>}
        {action === "query" && <textarea autoFocus className="h-48 resize-none rounded-lg border border-border-theme bg-bg-base p-3 font-mono"
          aria-label="SQL" placeholder="SELECT * FROM …" value={value} onChange={event => setValue(event.target.value)} />}
        {action === "createDb" && <Input autoFocus label={t("database.db")} value={value} onChange={event => setValue(event.target.value)} />}
        {duplicate && <p role="alert" className="text-red-600 dark:text-red-400">{t("database.duplicateDb")}</p>}
        {!remove && <p className="text-xs text-text-secondary">{t(action === "query" ? "database.queryHint" : action === "createDb" ? "database.createHint" : "database.localOnly")}</p>}
        <div className="flex justify-end gap-2">
          <Button variant="secondary" size="sm" onClick={onClose}>{t(action === "view" ? "common.close" : "common.cancel")}</Button>
          {action !== "view" && <Button size="sm" type="submit" variant={remove ? "danger" : "primary"} disabled={!!duplicate || (!remove && !value.trim())}>
            {t(remove ? "database.delete" : "common.save")}
          </Button>}
        </div>
      </form>
    </DialogContent>
  </Dialog>;
}
