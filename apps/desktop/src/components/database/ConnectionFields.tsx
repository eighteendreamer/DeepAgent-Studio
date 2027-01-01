import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "../shadcn/arc/button";
import { Input } from "../shadcn/arc/input";
import { PasswordField } from "../shadcn/arc/password-field";
import { Switch } from "../shadcn/arc/switch";
import tokens from "../shadcn/arc/control-tokens.module.css";
import { Select } from "../arc/select/select";
import { catalog } from "./catalog";
import { isFile, isJdbc, isRedis, parseConnectionUri, type Connection } from "./connections";

interface Props {
  draft: Connection;
  tab: string;
  notify: (key: string) => void;
  update: (change: Partial<Connection>) => void;
}

export function ConnectionFields({ draft, tab, update, notify }: Props) {
  const { t } = useTranslation();
  const [uri, setUri] = useState("");
  const { engine, options: o } = draft;
  const profile = catalog[engine];
  const text = (key: string) => t("database." + key);
  const set = (key: string, value: string) => update({ options: { ...o, [key]: value } });
  const input = (key: string, label = key, numeric = false) =>
    <Input key={key} label={text(label)} value={o[key] ?? ""} type={numeric ? "number" : "text"}
      min={numeric ? 1 : undefined} max={numeric ? 65535 : undefined} onChange={event => set(key, event.target.value)} />;
  const secret = (key: string) => <PasswordField label={text(key)} value={o[key] ?? ""} autoComplete="new-password"
    messages={{ showPassword: text("showPassword"), hidePassword: text("hidePassword") }} onChange={event => set(key, event.target.value)} />;
  const toggle = (key: string) => <Switch key={key} type="button" label={text(key)} checked={o[key] === "1"}
    onCheckedChange={checked => set(key, checked ? "1" : "")} />;
  const select = (key: string, choices: string[]) => <Select label={text(key)} value={o[key]} onValueChange={value => set(key, value)}
    popupClassName={tokens.tokens + " db-options"} options={choices.map(value => ({ value, label: /^[a-z]/.test(value) ? text(value) : value }))} />;
  const file = (key: string, value = o[key] ?? "", onChange = (v: string) => set(key, v)) =>
    <div className="db-file" key={key}>
      <Input label={text(key)} value={value} onChange={event => onChange(event.target.value)} />
      <label className="relative cursor-pointer rounded-lg border border-border-theme px-3 py-1.5 text-sm focus-within:ring-2">
        {t("common.browse")}
        <input type="file" className="sr-only" aria-label={text(key) + " " + t("common.browse")}
          onChange={event => { const picked = event.target.files?.[0]; if (picked) onChange(picked.name); }} />
      </label>
    </div>;
  function parse() {
    const fields = parseConnectionUri(uri, engine);
    if (!fields) { notify("invalidUri"); return; }
    update({ host: fields.host, port: fields.port, username: fields.username, database: fields.database,
      options: { ...o, password: fields.options.password ?? "" } });
    setUri("");
  }

  if (tab === "advanced") return <div className="db-fields">
    <div className="db-pair">{input("timeout", "timeout", true)}{input("readTimeout", "readTimeout", true)}</div>
    {select("encoding", ["UTF-8", "GBK", "GB18030", "BIG5", "ISO-8859-1"])}
    {input("visibleDbs")}{input("note")}{toggle("readOnly")}
  </div>;
  if (tab === "ssl") return <div className="db-fields">
    {toggle("tls")}
    {o.tls && <>{select("tlsMode", ["require", "verifyCa", "verifyFull"])}{file("ca")}{file("cert")}{file("certKey")}</>}
  </div>;
  if (tab === "transport") return <div className="db-fields">
    {select("route", ["direct", "ssh", "HTTP", "SOCKS5"])}
    {o.route === "ssh" && <>
      <div className="db-address">{input("sshHost", "host")}{input("sshPort", "port", true)}</div>
      <div className="db-pair">{input("sshUser", "username")}{select("auth", ["password", "key"])}</div>
      {o.auth === "key" ? <>{file("key")}{secret("passphrase")}</> : secret("sshPassword")}
    </>}
    {["HTTP", "SOCKS5"].includes(o.route) && <>
      <div className="db-address">{input("proxyHost")}{input("proxyPort", "port", true)}</div>
      <div className="db-pair">{input("proxyUser", "username")}{secret("proxyPassword")}</div>
    </>}
  </div>;

  const databaseLabel = engine === "oracle" ? "service" : isRedis(engine) ? "dbIndex" :
    profile.category === "registry_config" ? "namespace" : profile.category === "mq" ? "vhost" :
      profile.category === "timeseries" ? "bucket" : "defaultDb";
  return <div className="db-fields">
    {!isFile(engine) && !isJdbc(engine) && <div className="db-file">
      <Input label={text("uri")} type="password" autoComplete="new-password" placeholder={profile.driver + "://user@localhost:" + profile.port + "/db"}
        value={uri} onChange={event => setUri(event.target.value)}
        onKeyDown={event => { if (event.key === "Enter" && !event.nativeEvent.isComposing) parse(); }} />
      <Button variant="secondary" size="sm" disabled={!uri} onClick={parse}>{text("parse")}</Button>
    </div>}
    <Input label={text("name")} maxLength={80} value={draft.name} onChange={event => update({ name: event.target.value })} />
    {isFile(engine) ? <>
      {select("fileMode", ["existing", "create"])}{file("file", draft.host, host => update({ host }))}
    </> : isJdbc(engine) ? <>
      <Input label="JDBC URL" placeholder="jdbc:mysql://localhost:3306/db" value={draft.host} onChange={event => update({ host: event.target.value })} />
      {input("driverClass")}{file("driverJar")}
    </> : <>
      <div className="db-address">
        <Input label={text("host")} value={draft.host} onChange={event => update({ host: event.target.value })} />
        <Input label={text("port")} type="number" min={1} max={65535} value={draft.port || ""} onChange={event => update({ port: Number(event.target.value) })} />
      </div>
      <Input label={text(databaseLabel)} type={isRedis(engine) ? "number" : "text"} min={0} max={255} value={draft.database}
        placeholder={engine === "oracle" ? "ORCL / XEPDB1" : text("optional")} onChange={event => update({ database: event.target.value })} />
      {engine === "mongodb" && input("authDb")}
      {engine === "kafka" && input("clientId")}
      {engine === "influxdb" && input("organization")}
    </>}
    <div className="db-pair">
      <Input label={text("username")} value={draft.username} onChange={event => update({ username: event.target.value })} />
      {secret("password")}
    </div>
    {toggle("remember")}
  </div>;
}
