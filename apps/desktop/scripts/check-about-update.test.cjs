const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const source = fs.readFileSync(path.resolve(__dirname, '../src/components/settings/AboutSettings.tsx'), 'utf8');

test('about update uses messages and the shared automatic download path', () => {
  assert.match(source, /import \{ message \} from "\.\.\/message"/);
  assert.doesNotMatch(source, /正在检查更新/);
  assert.match(source, /发现新版本 .*，正在下载/);
  assert.match(source, /const downloaded = await downloadUpdateForNextShutdown\(\)/);
  assert.match(source, /message\.success\("更新已下载，退出应用时自动安装"\)/);
  assert.doesNotMatch(source, /updateDialogOpen|<Dialog open=\{updateDialogOpen\}/);
});
