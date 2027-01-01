import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronRight, LayoutGrid, List, Search, Star } from "lucide-react";
import { Dialog, DialogContent } from "../arc/dialog/dialog";
import { Button } from "../shadcn/arc/button";
import { Input } from "../shadcn/arc/input";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../shadcn/arc/tabs";
import tokens from "../shadcn/arc/control-tokens.module.css";
import { EngineIcon } from "./EngineIcon";
import { ConnectionFields } from "./ConnectionFields";
import { catalog, engines, type Engine } from "./catalog";
import { createConnection, forWindow, isFile, isJdbc, validate, type Connection } from "./connections";
import "./wizard.css";

const categories = ["favorites", "sql", "analytics", "domestic", "lightweight", "document", "graph_ai",
  "timeseries", "mq", "registry_config", "plugins"] as const;
type Category = typeof categories[number];

export interface PickerPreferences { favorites: Engine[]; list: boolean }
interface Props {
  connection?: Connection;
  connections: Connection[];
  preferences: PickerPreferences;
  onPreferences: (value: PickerPreferences) => void;
  onSave: (connection: Connection) => void;
  onClose: () => void;
}

export function ConnectionDialog({ connection, connections, preferences, onPreferences, onSave, onClose }: Props) {
  const { t } = useTranslation();
  const { favorites, list } = preferences;
  const [category, setCategory] = useState<Category>(favorites.length ? "favorites" : "sql");
  const [selected, setSelected] = useState<Engine>(connection?.engine ?? favorites[0] ?? "mysql");
  const [draft, setDraft] = useState(connection);
  const [search, setSearch] = useState("");
  const [tab, setTab] = useState("general");
  const [message, notify] = useState("");
  const filter = search.trim().toLowerCase();
  const groups = categories.filter(key => filter ? key !== "favorites" : key === category)
    .map(key => ({ key, items: key === "favorites" ? favorites : engines.filter(id => catalog[id].category === key &&
      (catalog[id].name + " " + id).toLowerCase().includes(filter)) }));
  const results = groups.flatMap(group => group.items);
  const active = results.includes(selected) ? selected : results[0];

  function next(id: Engine) {
    const initial = createConnection(id);
    const base = initial.name;
    let suffix = 2;
    while (connections.some(c => c.name === initial.name)) initial.name = base + " " + suffix++;
    setDraft(initial);
    setSelected(id);
    setTab("general");
    notify("");
  }
  function submit(action: "test" | "save" | "connect") {
    if (!draft) return;
    const error = validate(draft, connections);
    if (error) { setTab(error[0]); notify(error[1]); return; }
    if (action === "test") { notify("checked"); return; }
    onSave(forWindow({ ...draft, opened: action === "connect" || draft.opened }));
  }
  const tabs = draft && !isFile(draft.engine) && !isJdbc(draft.engine)
    ? ["general", "ssl", "transport", "advanced"] : ["general", "advanced"];
  const title = draft ? t(connection ? "database.editKind" : "database.newKind", { kind: catalog[draft.engine].name }) : t("database.new");
  return <Dialog open onOpenChange={open => { if (!open) onClose(); }}>
    <DialogContent title={title} className={tokens.tokens + " database-wizard " + (draft ? "db-config" : "db-picker")}>
      {!draft ? <>
        <div className="db-picker-toolbar">
          <div className="db-view-switch">
            {[false, true].map(mode => <button key={String(mode)} aria-pressed={list === mode}
              aria-label={t(mode ? "database.listMode" : "database.gridMode")} onClick={() => onPreferences({ favorites, list: mode })}>
              {mode ? <List size={16} /> : <LayoutGrid size={16} />}
            </button>)}
          </div>
          <div className="relative min-w-0 flex-1">
            <Search size={16} className="pointer-events-none absolute left-2.5 top-1/2 -translate-y-1/2 text-text-secondary" />
            <Input type="search" autoFocus aria-label={t("database.searchKinds")} placeholder={t("database.searchKinds")}
              value={search} onChange={event => setSearch(event.target.value)}
              onKeyDown={event => { if (event.key === "Enter" && !event.nativeEvent.isComposing && active) next(active); }} />
          </div>
          <Button variant="secondary" size="sm" className="ml-auto" onClick={() => next("jdbc")}>
            <EngineIcon engine="jdbc" size={20} />{t("database.jdbc")}
          </Button>
        </div>
        <div className="db-picker-body">
          <nav aria-label={t("database.categories")}>
            {categories.map(key => <button key={key} aria-pressed={!filter && category === key}
              onClick={() => { setSearch(""); setCategory(key); }}>{t("database.category." + key)}</button>)}
          </nav>
          <div className="db-results" key={category + filter} onScroll={e => e.stopPropagation()}>
            {groups.map(({ key, items }) => !!items.length && <section key={key}>
              {filter && <h3>{t("database.category." + key)}</h3>}
              <div className={list ? "db-kind-list" : "db-kind-grid"}>
                {items.map(id => {
                  const favorite = favorites.includes(id);
                  const name = catalog[id].name;
                  return <div className="relative" key={id}>
                    <button className="db-kind" data-db-option={id} aria-pressed={id === active}
                      onClick={() => setSelected(id)} onDoubleClick={() => next(id)}
                      onKeyDown={event => { if (event.key === "Enter") { event.preventDefault(); next(id); } }}>
                      <span><EngineIcon engine={id} size={list ? 19 : 24} /></span>{name}
                    </button>
                    <button className="db-star" aria-pressed={favorite}
                      aria-label={t(favorite ? "database.unfavorite" : "database.favorite", { name })}
                      onClick={() => onPreferences({ list, favorites: favorite ? favorites.filter(item => item !== id) : [...favorites, id] })}>
                      <Star size={14} fill={favorite ? "currentColor" : "none"} />
                    </button>
                  </div>;
                })}
              </div>
            </section>)}
            {!active && <p className="db-picker-empty">{t(filter ? "database.noKinds" : category === "favorites" ? "database.noFavorites" : "database.noPlugins")}</p>}
          </div>
        </div>
        <footer className="db-wizard-footer">
          {active && <><EngineIcon engine={active} size={16} /><span className="truncate">{t("database.selectedKind", { name: catalog[active].name })}</span></>}
          <Button size="sm" className="ml-auto" disabled={!active} onClick={() => next(active)}>{t("database.forward")}<ChevronRight size={16} /></Button>
        </footer>
      </> : <>
        <Tabs value={tab} className="db-config-tabs" onValueChange={value => { setTab(value); notify(""); }}>
          <TabsList aria-label={title}>{tabs.map(key => <TabsTrigger key={key} value={key}>
            {t("database." + key)}
          </TabsTrigger>)}</TabsList>
          <TabsContent key={tab} value={tab}>
            <ConnectionFields draft={draft} tab={tab} notify={notify} update={change => { setDraft({ ...draft, ...change }); notify(""); }} />
          </TabsContent>
        </Tabs>
        <p role={message && message !== "checked" ? "alert" : "status"} className="db-validation">{t("database." + (message || "localOnly"))}</p>
        <footer className="db-wizard-footer">
          {!connection && <Button size="sm" variant="ghost" onClick={() => { setDraft(undefined); notify(""); }}>{t("database.back")}</Button>}
          <Button size="sm" variant="secondary" onClick={() => submit("test")}>{t("database.test")}</Button>
          <span className="flex-1" />
          <Button size="sm" variant="secondary" onClick={onClose}>{t("common.cancel")}</Button>
          <Button size="sm" variant="secondary" onClick={() => submit("save")}>{t("common.save")}</Button>
          <Button size="sm" onClick={() => submit("connect")}>{t("database.saveConnect")}</Button>
        </footer>
      </>}
    </DialogContent>
  </Dialog>;
}
