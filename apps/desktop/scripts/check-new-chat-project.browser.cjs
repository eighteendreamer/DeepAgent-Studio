// Real rail/sidebar and production App callbacks, synthetic projects and backend.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const ts = require('typescript');
const { chromium } = require(process.env.UI_AUDIT_PLAYWRIGHT || 'playwright');

(async () => {
  const root = path.resolve(__dirname, '..');
  const out = path.join(root, 'target/new-chat-project'); fs.mkdirSync(out, { recursive: true });
  const source = fs.readFileSync(path.join(root, 'src/App.tsx'), 'utf8');
  const ast = ts.createSourceFile('App.tsx', source, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  const callbacks = [];
  function visit(node) {
    if (ts.isVariableDeclaration(node) && ['navigateTo', 'onSelect', 'onSelectProject', 'onNewChat'].includes(node.name.getText(ast))) callbacks.push(node.getText(ast));
    ts.forEachChild(node, visit);
  }
  visit(ast);
  fs.writeFileSync(path.join(out, 'index.html'), '<html><body><div id="root"></div><script type="module" src="./fixture.tsx"></script></body></html>');
  fs.writeFileSync(path.join(out, 'fixture.tsx'), `
    import React, {useState,useRef,useCallback} from 'react';import {createRoot} from 'react-dom/client';
    import '/src/styles.css';import '/src/icons.ts';import '/src/i18n.ts';
    import {ThemeProvider} from '/src/theme/ThemeProvider';
    import {AppNavigationRail} from '/src/components/AppNavigationRail';
    import {Sidebar} from '/src/components/Sidebar';
    import {message} from '/src/components/message';
    const noop=()=>{},runUiTransition=fn=>fn();
    const projects=['cs-test','cs-workspace'].map(name=>({name,path:'D:/fixture/'+name,pinned:false,session_count:1,updated_at:1}));
    const sessions=[{id:'workspace-session',title:'工作区会话',project:'cs-workspace',mode:'normal',created_at:1,updated_at:1}, {id:'unassigned',title:'无项目会话',project:null,mode:'normal',created_at:1,updated_at:1}];
    window.savedProject='D:/fixture/cs-test';window.newChatLog=[];
    function Fixture(){
      const [view,setView]=useState('chat'),[activeId,setActiveId]=useState('workspace-session');
      const [activeProjectPath,setActiveProjectPath]=useState(window.savedProject);
      const navigationIntentRef=useRef(0),projectSelectionRef=useRef(null),pendingNewChatSectionRef=useRef(null);
      const activeIdRef=useRef(activeId);activeIdRef.current=activeId;
      const activePendingRunKeyRef=useRef(null);
      const detailRef=useRef(null);detailRef.current={summary:{id:activeId},project_path:activeId==='workspace-session'?'D:/fixture/cs-workspace':null};
      const activeRunIdsRef=useRef(new Set()), liveTranscripts=useRef(new Map());
      const sessionPrefetch={peek:()=>undefined,take:async()=>{throw Error('unexpected read')}};
      const setMessages=noop,setChatFrameKey=noop,setActivePendingRunKey=noop;
      const [navState,setNavState]=useState({history:[],index:-1});
      const setActiveProject=async path=>{
        window.newChatLog.push(['save',path]);
        if(window.delayProject)await new Promise(resolve=>window.releaseProject=resolve);
        if(window.failProject)throw Error('合成目录不可用');
        window.savedProject=path;
      };
      ${callbacks.map(code => 'const ' + code + ';').join('\n')}
      return <div className="app-workspace" style={{height:'100vh',display:'flex'}}>
        <AppNavigationRail activeSurface={view} onNewChat={()=>void onNewChat()} onHome={()=>navigateTo(activeId,'start')} onOpenSettings={()=>navigateTo(activeId,'settings')}
          onOpenSearch={noop} onOpenCustomize={noop} onOpenKnowledge={noop} onOpenAutomation={noop} onOpenRemote={noop} onOpenDatabase={noop} onLogout={noop}/>
        <div style={{width:280,flexShrink:0}}><Sidebar sessions={sessions} projects={projects} activeId={activeId} activeProjectPath={activeProjectPath}
          onSelect={onSelect} onSelectProject={onSelectProject} onNewChat={onNewChat} onAddProject={noop} onCreateProject={noop} onPinSession={noop} onArchiveSession={noop} onArchiveAllSessions={noop}
          onRemoveProject={noop} onPinProject={noop} onOpenProject={noop} onOpenProjectMap={noop} onEditProject={noop} onAddProjectSection={noop} onArchiveProject={noop} onCollapse={noop}/></div>
        <main style={{padding:32}} data-view={view} data-project={activeProjectPath??''}>
          <h1>{view==='chat'?'正在查看：'+(activeId==='workspace-session'?'cs-workspace':'无项目'):view==='start'?'新对话：'+(activeProjectPath?.split('/').pop()??'无项目'):'设置'}</h1>
        </main>
      </div>;
    }createRoot(document.getElementById('root')).render(<ThemeProvider><Fixture/></ThemeProvider>);
  `);
  const {createServer}=await import('vite');const {default:react}=await import('@vitejs/plugin-react');
  const server=await createServer({root,configFile:false,logLevel:'error',cacheDir:path.join(out,'.vite'),css:{postcss:root},plugins:[react()],optimizeDeps:{entries:[path.join(out,'index.html')]},server:{host:'127.0.0.1',port:Number(process.env.UI_AUDIT_PORT || 0),watch:null}});
  let browser,page;const errors=[];
  try{
    await server.listen();browser=await chromium.launch({headless:true,channel:process.platform==='win32'?'msedge':undefined});
    page=await browser.newPage({viewport:{width:1280,height:850},reducedMotion:'reduce'});page.on('pageerror',e=>errors.push(e.message));
    const url=server.resolvedUrls.local[0]+'target/new-chat-project/index.html';
    const rail=()=>page.locator('[data-nav="new-chat"]');
    const expectDraft=project=>page.locator('main[data-view="start"][data-project="'+(project??'')+'"]').waitFor();
    await page.goto(url);await page.getByRole('heading',{name:'正在查看：cs-workspace'}).waitFor();
    await rail().click();await expectDraft('D:/fixture/cs-workspace');
    assert.equal(await page.evaluate(()=>window.savedProject),'D:/fixture/cs-workspace');
    await page.screenshot({path:path.join(out,'inherited-project.png')});
    await page.reload();await page.locator('[data-session-id="unassigned"] .sidebar-session-trigger').click();await rail().click();await expectDraft(null);
    await page.reload();const group=page.locator('.sidebar-project-row').filter({has:page.locator('.sidebar-project-title',{hasText:/^cs-test$/})});
    await group.hover();
    await group.getByRole('button',{name:'新对话',exact:true}).click();await expectDraft('D:/fixture/cs-test');
    await page.reload();await page.evaluate(()=>window.delayProject=true);await rail().click();
    await page.waitForFunction(()=>typeof window.releaseProject==='function');
    assert.equal(await page.locator('main').getAttribute('data-view'),'chat');
    await page.evaluate(()=>window.releaseProject());await expectDraft('D:/fixture/cs-workspace');
    await page.reload();await page.evaluate(()=>window.failProject=true);await rail().click();
    await page.locator('#message-root [role="alert"]').getByText(/合成目录不可用/).waitFor();
    assert.equal(await page.locator('main').getAttribute('data-view'),'chat');
    await page.reload();await page.evaluate(()=>window.delayProject=true);await rail().click();
    await page.waitForFunction(()=>typeof window.releaseProject==='function');await page.locator('[data-session-id="unassigned"] .sidebar-session-trigger').click();
    await page.evaluate(()=>window.releaseProject());await page.getByRole('heading',{name:'正在查看：无项目'}).waitFor();
    assert.equal(await page.locator('main').getAttribute('data-view'),'chat');
    assert.deepEqual(errors,[]);console.log('PASS: rail inheritance, projectless session, explicit project, delayed backend, failure message and superseded navigation.');
  }catch(error){await page?.screenshot({path:path.join(out,'failure.png')});console.error(errors);throw error;}
  finally{await browser?.close();await server.close();}
})().catch(error=>{console.error(error);process.exitCode=1;});
