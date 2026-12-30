import { useEffect, useRef, useState } from "react";
import { ChevronRight, CircleAlert, FolderOpen, Minus, ShieldCheck, SlidersHorizontal, UserRound, UsersRound, X } from "lucide-react";
import * as api from "./api";
import type { Environment, InstallOptions, InstallProgress, Scope } from "./api";
import brand from "./brand.svg";

type Page = "welcome" | "custom" | "installing" | "failed" | "done";
const defaults: InstallOptions = { scope: "personal", directory: "", desktop_shortcut: true, start_menu_shortcut: true, add_to_path: false, autostart: false };
const scopeNames = { personal: "仅当前用户", machine: "所有用户" };
const platformNames = { windows: "Windows", macos: "macOS", linux: "Linux" };
function platformLabel({platform, arch}: Environment) {
  return `${platformNames[platform]} ${arch === "x86_64" ? "x64" : arch === "aarch64" ? "ARM64" : arch}`;
}
const phaseText = { preparing: "正在准备安装包", installing: "正在安装文件", verifying: "正在校验安装文件", options: "正在应用安装选项", complete: "安装完成" };
const initialProgress: InstallProgress = { phase: "preparing", percent: 0, written_bytes: 0, total_bytes: 0 };

const artwork = <div className="art" aria-hidden="true">
  <svg viewBox="0 0 760 480" preserveAspectRatio="none">
    <defs>
      <linearGradient id="tide" x1="0" x2="1" y1="0" y2=".25">
        <stop stopColor="#557afa" stopOpacity=".32"/><stop offset=".38" stopColor="#7396ff" stopOpacity=".04"/>
        <stop offset=".6" stopColor="#8e89ff" stopOpacity=".06"/><stop offset="1" stopColor="#9e8bff" stopOpacity=".36"/>
      </linearGradient>
      <linearGradient id="sea" x1="0" x2="1" y1="0" y2="0">
        <stop stopColor="#537dfa"/><stop offset=".52" stopColor="#799bff" stopOpacity=".22"/><stop offset="1" stopColor="#7e68fc"/>
      </linearGradient>
    </defs>
    <path fill="url(#tide)" d="M-20 303C118 344 209 531 441 462S671 324 780 334V490H-20Z"/>
    <path fill="url(#tide)" opacity=".7" d="M-20 352C152 320 216 477 422 469S661 377 780 268V490H-20Z"/>
    <g stroke="url(#sea)" strokeWidth=".8" opacity=".38">
      {Array.from({ length: 24 }, (_, i) => {
        const f = i / 23;
        return <path key={i} d={`M-10 ${295+141*f} C140 ${343-34*f} 206 ${517+26*f} 431 ${458+38*f} S652 ${288+178*f} 780 ${330+80*f}`} />;
      })}
    </g>
  </svg>
</div>;

function Preferences({ options, save, disabled, platform }: { options: InstallOptions; save: (value: InstallOptions) => void; disabled: boolean; platform: Environment["platform"] }) {
  const dialog = useRef<HTMLDialogElement>(null);
  const [draft, setDraft] = useState(options);
  function toggle(key: keyof Omit<InstallOptions, "directory" | "scope">, label: string) {
    return <label className="preference">{label}<input type="checkbox" role="switch" checked={draft[key]}
      onChange={event => setDraft({ ...draft, [key]: event.target.checked })} /></label>;
  }
  return <>
    <button id="more" disabled={disabled} aria-haspopup="dialog" onClick={() => { setDraft(options); dialog.current?.showModal(); }}>
      <SlidersHorizontal />更多选项<ChevronRight />
    </button>
    <dialog ref={dialog} aria-labelledby="optionsTitle">
      <h2 id="optionsTitle">更多选项</h2>
      <form method="dialog" onSubmit={() => save(draft)}>
        {platform === "windows" && <>
          <p className="group">快捷方式 · {scopeNames[options.scope]}</p>
          {toggle("desktop_shortcut", "创建桌面快捷方式")}
          {toggle("start_menu_shortcut", "添加到开始菜单")}
          <p className="group">仅当前账户</p>
          {toggle("add_to_path", "将 deepagent 加入 PATH")}
          {toggle("autostart", "登录 Windows 时启动")}
        </>}
        {platform === "linux" && <>
          <p className="group">{scopeNames[options.scope]}</p>
          {toggle("start_menu_shortcut", "添加到应用程序菜单")}
          <p className="group">仅当前账户</p>
          {toggle("desktop_shortcut", "创建桌面快捷方式")}
          {toggle("autostart", "登录时启动")}
        </>}
        {platform === "macos" && <>
          <p className="group">仅当前账户</p>
          {toggle("desktop_shortcut", "在桌面创建应用链接")}
        </>}
        <div className="actions"><button type="button" onClick={() => dialog.current?.close()}>取消</button><button type="submit" className="primary">完成</button></div>
      </form>
    </dialog>
  </>;
}

export function App() {
  const [page, setPage] = useState<Page>("welcome");
  const [environment, setEnvironment] = useState<Environment | null>(null);
  const [options, setOptions] = useState(defaults);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [checking, setChecking] = useState(true);
  const [installedFiles, setInstalledFiles] = useState(false);
  const [progress, setProgress] = useState(initialProgress);
  const paths = useRef<Partial<Record<Scope, string>>>({});
  const request = useRef(0);
  const heading = useRef<HTMLHeadingElement>(null);
  const operation = useRef(false);

  async function inspect(scope?: Scope, directory?: string) {
    const revision = ++request.current;
    setChecking(true); setError("");
    try {
      const next = await api.checkEnvironment(scope, directory);
      if (revision !== request.current) return;
      paths.current[next.scope] = next.directory;
      setEnvironment(next);
      setOptions(current => ({ ...current,
        ...(!current.directory && {desktop_shortcut: next.platform === "windows", start_menu_shortcut: next.platform !== "macos"}),
        scope: next.scope, directory: next.directory }));
    } catch (e) {
      if (revision === request.current) setError(String(e));
    } finally { if (revision === request.current) setChecking(false); }
  }
  useEffect(() => { void inspect(); return () => { request.current++; }; }, []);
  useEffect(() => { heading.current?.focus(); }, [page]);

  async function browse() {
    setChecking(true); setError("");
    try {
      const directory = await api.chooseDirectory(options.directory);
      if (directory) await inspect(options.scope, directory);
    } catch (e) { setError(String(e)); }
    finally { setChecking(false); }
  }
  async function begin() {
    if (operation.current || blocked) return;
    operation.current = true; setBusy(true); setError(""); setProgress(initialProgress); setPage("installing");
    let unlisten: (() => void) | undefined;
    try {
      unlisten = await api.onProgress(setProgress);
      if (!installedFiles) { await api.install(options); setInstalledFiles(true); }
      await api.applyOptions();
      setPage("done");
    } catch (e) {
      const cancelled = ["UAC_CANCELLED", "AUTH_CANCELLED"].includes(String(e));
      setError(cancelled ? "已取消管理员授权，安装尚未开始。" : String(e));
      setPage(cancelled ? "custom" : "failed");
    } finally { unlisten?.(); setBusy(false); operation.current = false; }
  }
  async function launch() {
    if (operation.current) return;
    operation.current = true; setBusy(true); setError("");
    try { await api.launchApp(); }
    catch (e) { setError(String(e)); setBusy(false); operation.current = false; }
  }
  const machine = options.scope === "machine";
  const installed = environment?.installed;
  const locked = !!installed && environment.platform === "windows";
  const lowSpace = environment && environment.available_bytes < environment.required_bytes;
  const blocked = checking || !environment?.payload_available || !!environment.destination_error || Boolean(lowSpace);
  const notice = error || environment?.destination_error || (lowSpace ? "目标磁盘空间不足，请更换安装位置。" : environment && !environment.payload_available ? "未找到安装包，请检查安装文件是否完整。" : "");
  const close = () => api.closeInstaller().catch(e => setError(String(e)));
  const pending = progress.phase === "installing" || progress.phase === "preparing";
  const hero = <img className="hero mark" src={brand} alt="" />;
  const title = (text: string) => <h1 ref={heading} tabIndex={-1}>{text}</h1>;

  return <div className="window" data-page={page}>
    {artwork}
    <header data-tauri-drag-region>
      <div className="brand" data-tauri-drag-region><img className="mark" src={brand} alt="" />DeepAgent Studio</div>
      <div className="controls">
        <button aria-label="最小化" onClick={() => void api.minimize().catch(e => setError(String(e)))}><Minus /></button>
        <button id="close" aria-label="关闭安装程序" disabled={busy} onClick={close}><X /></button>
      </div>
    </header>
    <main><section key={page} id={page} className={page === "custom" ? "" : "center"}>
      {page === "welcome" && <>
        {hero}{title("DeepAgent Studio")}
        <p className="sub">{environment ? `${platformLabel(environment)}　·　${scopeNames[options.scope]}` : "正在检查环境…"}</p>
        <button className="primary" disabled={blocked} onClick={begin}>{machine && <ShieldCheck />}{checking ? "正在检查环境" : installed ? "升级安装" : "立即安装"}</button>
        <button className="quiet" onClick={() => setPage("custom")}>自定义安装<ChevronRight /></button>
      </>}
      {page === "custom" && <>
        {title("自定义安装")}
        <div className="form-field">
          <span className="field-name" id="scopeLabel">安装范围</span>
          <div className="segment" role="radiogroup" aria-labelledby="scopeLabel">
            {(["personal", "machine"] as const).map(scope => <label key={scope}>
              <input type="radio" name="scope" value={scope} id={scope} checked={scope === options.scope}
                disabled={checking || (locked && scope !== options.scope)} onChange={() => void inspect(scope, paths.current[scope])} />
              {scope === "machine" ? <UsersRound /> : <UserRound />}{scopeNames[scope]}
            </label>)}
          </div>
        </div>
        <div className="form-field">
          <span className="field-name" id="locationLabel">安装位置</span>
          <div className="location">
            <div className="path-box"><FolderOpen /><output id="path" aria-labelledby="locationLabel" title={options.directory}>{options.directory}</output></div>
            <button id="change" aria-label="浏览安装文件夹" aria-describedby="path" disabled={checking || locked} onClick={browse}>浏览…</button>
          </div>
        </div>
        {environment && <Preferences options={options} save={setOptions} disabled={checking} platform={environment.platform} />}
        <footer>
          <span id="notice" role={notice ? "alert" : "status"} className={notice ? "error" : ""}>{notice || (checking ? "正在检查安装位置…" : [locked ? "沿用已有安装范围和位置" : installed && "将升级此位置的应用", machine && "需要管理员授权"].filter(Boolean).join(" · "))}</span>
          <button id="back" disabled={checking} onClick={() => { setError(""); setPage("welcome"); }}>返回</button>
          <button className="primary" disabled={blocked} onClick={begin}>{machine && <ShieldCheck />}{installed ? "升级安装" : "开始安装"}</button>
        </footer>
      </>}
      {page === "installing" && <>
        {hero}{title("正在安装")}
        <div className="progress">
          <progress max="100" value={pending ? undefined : progress.percent} aria-label="安装进度" />
          <div className="sub" role="status"><span>{phaseText[progress.phase]}</span><span>{pending ? scopeNames[options.scope] : `${progress.percent}%`}</span></div>
        </div>
      </>}
      {page === "failed" && <>
        <CircleAlert className="failure" />{title("安装失败")}
        {installedFiles && <p className="sub">安装文件已保留，请重试应用选项。</p>}
        <p className="error" role="alert">{error}</p>
        <div className="actions">
          <button onClick={close}>退出安装</button>
          {!installedFiles && <button onClick={() => { setError(""); setPage("custom"); }}>返回安装设置</button>}
          <button className="primary" onClick={begin}>{installedFiles ? "重试应用选项" : "重试安装"}</button>
        </div>
      </>}
      {page === "done" && <>
        {hero}{title("安装完成")}<p className="sub">已为{machine ? "所有用户" : "当前用户"}安装 DeepAgent Studio</p>
        <button className="primary" onClick={launch} disabled={busy}>{busy ? "正在启动…" : "打开 DeepAgent Studio"}</button>
        <button className="quiet" disabled={busy} onClick={close}>稍后打开</button>
      </>}
    </section></main>
    {notice && (page === "welcome" || page === "done") && <div className="message" role="alert">{notice}
      {!environment && <button onClick={() => void inspect()}>重新检查</button>}
    </div>}
  </div>;
}
