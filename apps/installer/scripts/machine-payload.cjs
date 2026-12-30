const fs = require("node:fs");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { parseInstallFiles, hash } = require("./stage-payload.cjs");

// Keep Tauri's exact file list, registry view, upgrade and uninstall logic.
// Fail on template drift instead of emitting a second currentUser installer.
function machineScript(source, output) {
  parseInstallFiles(source);
  if (!/^!include "[^"\r\n]+[\\/]bootstrapper-hooks\.nsh"$/m.test(source) ||
      !/^!define ARCH "x64"$/m.test(source) ||
      !/!if "\$\{INSTALLMODE\}" == "perMachine"\s+RequestExecutionLevel admin/.test(source) ||
      !/^!define OUTFILE "nsis-output\.exe"$/m.test(source) || /["$\r\n]/.test(output)) {
    throw new Error("Unexpected Tauri NSIS machine template or output path");
  }
  return "!define DEEPAGENT_MACHINE\n" + source.replace(/^\uFEFF/, "")
    .replace(/^!define INSTALLMODE "currentUser"$/m, '!define INSTALLMODE "perMachine"')
    .replace(/^!define OUTFILE "nsis-output\.exe"$/m, `!define OUTFILE "${output}"`)
    // The options helper removes only owned Run entries for the invoking account.
    .replace(/^\s*DeleteRegValue HKCU "Software\\Microsoft\\Windows\\CurrentVersion\\Run" "\$\{PRODUCTNAME\}"$/m, "");
}

async function compile(script, folder) {
  const output = path.resolve(folder, "machine.exe");
  const input = path.resolve(folder, "machine.nsi");
  const compiler = process.env.DEEPAGENT_NSIS || path.join(process.env.LOCALAPPDATA, "tauri", "NSIS", "makensis.exe");
  fs.writeFileSync(input, machineScript(fs.readFileSync(script, "utf8"), output));
  execFileSync(compiler, ["/V2", "/INPUTCHARSET", "UTF8", "/NOCD", input],
    { cwd: path.dirname(path.resolve(script)), stdio: "inherit", windowsHide: true });
  fs.writeFileSync(path.join(folder, "machine.sha256"), await hash(output));
}

module.exports = { machineScript };
if (require.main === module) compile(...process.argv.slice(2)).catch(e => {
  console.error(e);
  process.exitCode = 1;
});
