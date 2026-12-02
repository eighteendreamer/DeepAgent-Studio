// Opt-in experiment, not a production SSH executor.
// DA_TEST_BASH points to a real Bash. DA_PROBE_CANDIDATE=1 reproduces the
// proposed chunk parser; the default uses complete byte frames as a control.
const assert = require('node:assert/strict');
const { test } = require('node:test');
const { spawn, execFileSync } = require('node:child_process');
const { randomUUID } = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const bash = process.env.DA_TEST_BASH;
const candidate = process.env.DA_PROBE_CANDIDATE === '1';
const tag = '0123456789abcdef0123456789abcdef';
const quote = value => `'${value.replace(/'/g, `'\\''`)}'`;

function commandLine(command, id) {
  const encoded = Buffer.from(command).toString('base64');
  return `eval "$(printf %s ${encoded} | base64 -d)" </dev/null 2>&1; printf '\\n__DA_${id}_%d__\\n' $?\n`;
}

// Mirrors the supplied Rust while-let/find/from_utf8_lossy algorithm, including
// its premature completion and ExtendedData behavior. Only test data enters it.
function proposedParse(messages, id) {
  let output = '';
  const marker = `__DA_${id}_`;
  for (const message of messages) {
    if (message.kind !== 'data') return { error: 'shell closed' };
    output += message.data.toString('utf8');
    const at = output.indexOf(marker);
    if (at >= 0) {
      const code = output.slice(at + marker.length).split('__')[0];
      return { code: /^-?\d+$/.test(code) ? Number(code) : -1, output: output.slice(0, at).trimEnd() };
    }
  }
  return null;
}

function completeFrame(messages, id) {
  const output = Buffer.concat(messages.filter(m => m.kind === 'data' || m.kind === 'extended').map(m => m.data));
  const marker = Buffer.from(`\n__DA_${id}_`);
  let offset = 0;
  for (;;) {
    const at = output.indexOf(marker, offset);
    if (at < 0) return null;
    const end = output.indexOf('\n', at + marker.length);
    if (end < 0) return null;
    const trailer = output.subarray(at + marker.length, end).toString('ascii');
    const match = /^(\d{1,3})__\r?$/.exec(trailer);
    if (match && Number(match[1]) <= 255) {
      return { code: Number(match[1]), output: output.subarray(0, at).toString('utf8').trimEnd() };
    }
    offset = end + 1;
  }
}

const parse = candidate ? proposedParse : completeFrame;
const data = value => ({ kind: 'data', data: Buffer.from(value) });

test('a marker prefix alone cannot complete a command', () => {
  assert.equal(parse([data(`result\n__DA_${tag}_`)], tag), null);
});

test('a split exit-code terminator cannot complete a command', () => {
  assert.equal(parse([data(`result\n__DA_${tag}_7_`)], tag), null);
});

test('every byte split, including Chinese UTF-8 and the sentinel, preserves output and status', () => {
  const bytes = Buffer.from(`中文结果\n__DA_${tag}_7__\n`);
  for (let at = 1; at < bytes.length; at++) {
    const messages = [data(bytes.subarray(0, at)), data(bytes.subarray(at))];
    assert.deepEqual(parse(messages, tag), { code: 7, output: '中文结果' }, `byte split ${at}`);
  }
});

test('SSH ExtendedData is output, not proof the shell closed', () => {
  assert.deepEqual(parse([
    { kind: 'extended', data: Buffer.from('diagnostic\n') },
    data(`result\n__DA_${tag}_9__\n`),
  ], tag), { code: 9, output: 'diagnostic\nresult' });
});

test('echoed wrapper text is not a completed sentinel line', () => {
  assert.equal(parse([data(commandLine('true', tag))], tag), null);
});

test('the pre-upgrade tool event really writes an extra command without waiting for terminal output', () => {
  const ts = require('typescript');
  const vm = require('node:vm');
  const root = path.resolve(__dirname, '../../..');
  const history = execFileSync('git', ['show', 'a14ecd0a^:apps/desktop/src/components/remote/FloatingChat.tsx'], { cwd: root, encoding: 'utf8', windowsHide: true });
  const source = ts.createSourceFile('FloatingChat.tsx', history, ts.ScriptTarget.Latest, true, ts.ScriptKind.TSX);
  let handler;
  function visit(node) {
    if (ts.isVariableDeclaration(node) && node.name.getText(source) === 'handleRuntimeEvent') handler = node.initializer;
    ts.forEachChild(node, visit);
  }
  visit(source);
  assert.ok(handler, 'inspect the actual historical handler, not a rewritten approximation');
  const writes = [];
  const scope = {
    connectionId: 'fixture-connection', currentToolsRef: { current: [] }, setCurrentTools() {},
    sshPtyWrite: (connectionId, input) => {
      writes.push({ connectionId, input });
      return new Promise(() => {}); // No terminal output or completion is available.
    },
  };
  vm.createContext(scope);
  const compiled = ts.transpileModule(`globalThis.handle = (${handler.getText(source)});`, { compilerOptions: { target: ts.ScriptTarget.ES2022 } }).outputText;
  vm.runInContext(compiled, scope);
  const result = scope.handle({ type: 'tool_started', call_id: 'fixture', name: 'bash', input: { command: 'printf fixture' } });
  assert.equal(result, undefined, 'the event handler does not await execution');
  assert.deepEqual(writes, [{ connectionId: 'fixture-connection', input: 'printf fixture\r' }]);
  assert.equal(scope.currentToolsRef.current[0].status, 'running');
});

class BashFixture {
  constructor(directory) {
    this.output = Buffer.alloc(0);
    this.pending = null;
    this.exited = false;
    const env = { ...process.env, HOME: directory, HISTFILE: '/dev/null', TERM: 'dumb' };
    delete env.BASH_ENV;
    delete env.ENV;
    // Login + interactive semantics, deliberately excluding machine/user startup
    // files. Tests source a synthetic profile instead of executing personal rc.
    this.child = spawn(bash, ['--noprofile', '--norc', '--login', '-i'], { env, windowsHide: true });
    this.closed = new Promise(resolve => this.child.once('close', resolve));
    this.child.stdout.on('data', bytes => {
      this.output = Buffer.concat([this.output, bytes]);
      this.pending?.();
    });
    this.child.stderr.resume();
    this.child.on('error', error => { this.failure = error; this.pending?.(); });
    this.child.on('exit', () => { this.exited = true; this.pending?.(); });
    this.child.stdin.on('error', error => { this.failure = error; this.pending?.(); });
  }
  async run(command, timeoutMs = 4000) {
    assert.equal(this.pending, null, 'one outstanding command per shell');
    const start = this.output.length;
    const id = randomUUID().replaceAll('-', '');
    return new Promise((resolve, reject) => {
      const finish = (error, result) => {
        clearTimeout(timer);
        this.pending = null;
        error ? reject(error) : resolve(result);
      };
      const timer = setTimeout(() => finish(new Error('command timeout; shell state is unknown')), timeoutMs);
      this.pending = () => {
        const frame = completeFrame([data(this.output.subarray(start))], id);
        if (frame) finish(null, frame);
        else if (this.failure || this.exited) finish(this.failure || new Error('shell closed without completion'));
      };
      this.child.stdin.write(commandLine(command, id));
    });
  }
  async close() {
    if (!this.exited) this.child.kill();
    await this.closed;
  }
}

const real = { skip: !bash || !fs.existsSync(bash), timeout: 20000 };
async function withShell(work) {
  const directory = fs.mkdtempSync(path.join(os.tmpdir(), 'da-shell-feasibility-'));
  const shell = new BashFixture(directory);
  try {
    await shell.run('export PS1= PS2= PROMPT_COMMAND=; unset HISTFILE');
    await work(shell, directory);
  } finally {
    await shell.close();
    fs.rmSync(directory, { recursive: true, force: true });
  }
}

test('real Bash preserves cwd, exported variables, aliases and functions across commands', real, async () => {
  await withShell(async (shell, directory) => {
    const profile = path.join(directory, 'synthetic-profile');
    fs.writeFileSync(profile, "alias up='printf fixture-up'\nfixture_function() { printf fixture-function; }\n");
    const unix = directory.replaceAll('\\', '/').replace(/^([A-Za-z]):/, (_, drive) => `/${drive.toLowerCase()}`);
    const setup = await shell.run(`cd ${quote(unix)}; export DA_FIXTURE_ACTIVE=activated; . ./synthetic-profile`);
    assert.equal(setup.code, 0);
    const result = await shell.run('printf "cwd=%s env=%s\\n" "$PWD" "$DA_FIXTURE_ACTIVE"; up; fixture_function');
    assert.equal(result.code, 0);
    assert.ok(result.output.includes(`cwd=${unix} env=activated`), result.output);
    assert.ok(result.output.endsWith('fixture-upfixture-function'), result.output);
    const discovery = await shell.run('alias; compgen -A function');
    assert.ok(discovery.output.includes('alias up='));
    assert.ok(discovery.output.includes('fixture_function'));
  });
});

test('real Bash returns stdout and stderr even when the command exits nonzero', real, async () => {
  await withShell(async shell => {
    assert.deepEqual(await shell.run('printf stdout; printf stderr >&2; (exit 7)'), { code: 7, output: 'stdoutstderr' });
    assert.equal((await shell.run('printf still-alive')).output, 'still-alive');
  });
});

test('base64 wrapper preserves quotes, multiline commands and heredocs', real, async () => {
  await withShell(async shell => {
    const command = "cat <<'FIXTURE'\n中文 '$HOME' \"quoted\"\nFIXTURE\n";
    assert.deepEqual(await shell.run(command), { code: 0, output: '中文 \'$HOME\' "quoted"' });
  });
});

test('stdin isolation prevents read from consuming the next protocol command', real, async () => {
  await withShell(async shell => {
    const result = await shell.run('read -r value');
    assert.equal(result.code, 1, 'interactive input is deliberately unavailable');
    assert.equal((await shell.run('printf next-command')).output, 'next-command');
  });
});

test('a second persistent shell does not inherit the visible shell; one shared shell does', real, async () => {
  await withShell(async visible => {
    await withShell(async independent => {
      await visible.run('export DA_FIXTURE_VISIBLE=user-state; cd /tmp');
      assert.equal((await independent.run('printf "%s" "${DA_FIXTURE_VISIBLE-unset}"')).output, 'unset');
      const ai = await visible.run('printf "%s:%s" "$PWD" "$DA_FIXTURE_VISIBLE"; printf "\\nfrom-ai"');
      assert.equal(ai.output, '/tmp:user-state\nfrom-ai');
      assert.ok(visible.output.toString('utf8').includes('from-ai'));
      await visible.run('export DA_FIXTURE_VISIBLE=ai-state');
      assert.equal((await visible.run('printf "%s" "$DA_FIXTURE_VISIBLE"')).output, 'ai-state');
    });
  });
});

test('closing after timeout permits recovery but loses shell-local state', real, async () => {
  await withShell(async original => {
    await original.run('export DA_FIXTURE_TIMEOUT=before-timeout');
    await assert.rejects(original.run('sleep 0.4; printf late-output', 60), /timeout/);
    await original.close();
    await withShell(async replacement => {
      assert.equal((await replacement.run('printf "%s" "${DA_FIXTURE_TIMEOUT-unset}"')).output, 'unset');
      assert.equal((await replacement.run('printf recovered')).output, 'recovered');
    });
  });
});
