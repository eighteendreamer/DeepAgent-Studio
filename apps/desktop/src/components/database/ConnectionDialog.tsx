import { useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { X } from "lucide-react";
import { Button } from "../shadcn/button";
import { Dialog, DialogCloseIcon, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "../shadcn/dialog";
import { Input } from "../shadcn/input";
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "../shadcn/select";
import type { Connection } from "./preview";

const ports: Record<string, number> = { PostgreSQL: 5432, MySQL: 3306, MariaDB: 3306, "SQL Server": 1433 };

interface Props {
  connection?: Connection;
  connections: Connection[];
  trigger: RefObject<HTMLButtonElement | null>;
  onSave: (connection: Connection) => void;
  onClose: () => void;
}

export function ConnectionDialog({ connection, connections, trigger, onSave, onClose }: Props) {
  const { t } = useTranslation();
  const [engine, setEngine] = useState(connection?.engine ?? "PostgreSQL");
  const [name, setName] = useState(connection?.name ?? "");
  const duplicate = connections.some(item => item !== connection && item.name.toLowerCase() === name.trim().toLowerCase());
  const title = t(connection ? "database.edit" : "database.new");
  return <Dialog open onOpenChange={open => { if (!open) onClose(); }}>
    <DialogContent motionTrigger={trigger} aria-label={title} className="max-w-[480px]">
      <DialogHeader>
        <div>
          <DialogTitle className="text-lg">{title}</DialogTitle>
          <DialogDescription>{t("database.localOnly")}</DialogDescription>
        </div>
        <DialogCloseIcon aria-label={t("common.close")}><X size={16} /></DialogCloseIcon>
      </DialogHeader>
      <form className="flex min-h-0 flex-col" autoComplete="off" onSubmit={event => {
        event.preventDefault();
        if (duplicate || !name.trim()) return;
        const fields = new FormData(event.currentTarget);
        const value = (key: string) => String(fields.get(key) ?? "").trim();
        onSave({ name: name.trim(), engine, host: value("host"), port: Number(value("port")),
          database: value("database"), username: value("username") });
      }}>
        <div className="grid gap-4 overflow-y-auto px-6 pb-1 text-sm text-text-base [&_label]:grid [&_label]:gap-1.5">
          <label>{t("database.name")}
            <Input autoFocus required maxLength={80} value={name} placeholder="Studio Dev"
              onChange={event => setName(event.target.value)} aria-invalid={duplicate} />
            {duplicate && <span role="alert" className="text-xs text-red-600 dark:text-red-400">{t("database.duplicate")}</span>}
          </label>
          <div className="grid gap-1.5">
            {t("database.engine")}
            <Select value={engine} onValueChange={setEngine}>
              <SelectTrigger type="button" aria-label={t("database.engine")}><SelectValue /></SelectTrigger>
              <SelectContent>{Object.keys(ports).map(type => <SelectItem key={type} value={type}>{type}</SelectItem>)}</SelectContent>
            </Select>
          </div>
          <div className="grid grid-cols-[minmax(0,1fr)_104px] gap-3">
            <label>{t("database.host")}<Input name="host" required pattern="\S+" defaultValue={connection?.host ?? "localhost"} /></label>
            <label>{t("database.port")}<Input key={engine} name="port" type="number" required min={1} max={65535}
              defaultValue={engine === connection?.engine ? connection.port : ports[engine]} /></label>
          </div>
          <label>{t("database.db")}<Input name="database" required pattern=".*\S.*" defaultValue={connection?.database} placeholder="studio_dev" /></label>
          <label>{t("database.username")}<Input name="username" defaultValue={connection?.username} placeholder={t("database.optional")} /></label>
        </div>
        <DialogFooter>
          <Button variant="secondary" onClick={onClose}>{t("common.cancel")}</Button>
          <Button type="submit" disabled={duplicate || !name.trim()}>{t("common.save")}</Button>
        </DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
