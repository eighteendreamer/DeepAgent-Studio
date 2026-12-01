// Explicitly selected UAC acceptance target. Only synthetic data below its root.
using System;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Security.Principal;
using System.Web.Script.Serialization;
using System.Windows.Forms;

[assembly: AssemblyTitle("Native elevated acceptance fixture")]
[assembly: AssemblyProduct("Native acceptance fixture")]
[assembly: AssemblyVersion("1.0.0.0")]

static class Program
{
    [STAThread]
    static void Main(string[] args)
    {
        string root = Path.GetFullPath(args[0]);
        bool elevated = new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator);
        if (args[1] != "elevated-child") {
            if (elevated) {
                File.WriteAllText(Path.Combine(root, "fixture-launch-error"), "launcher-already-elevated");
                return;
            }
            var start = new ProcessStartInfo {
                FileName = Assembly.GetExecutingAssembly().Location,
                Arguments = "\"" + root + "\" elevated-child",
                UseShellExecute = true, Verb = "runas", WindowStyle = ProcessWindowStyle.Hidden
            };
            try { using (var child = Process.Start(start)) child.WaitForExit(); }
            catch (System.ComponentModel.Win32Exception error) {
                File.WriteAllText(Path.Combine(root, "fixture-launch-error"), error.NativeErrorCode.ToString());
            }
            return;
        }
        if (!elevated) throw new InvalidOperationException("fixture must have a real elevated token");
        Application.EnableVisualStyles();
        var editor = new TextBox { Text = "admin-seed", Multiline = true, Dock = DockStyle.Fill };
        var form = new Form { Text = "DeepAgent P2 admin acceptance - synthetic", Width = 440, Height = 240 };
        form.Controls.Add(editor);
        var json = new JavaScriptSerializer();
        var lifetime = Stopwatch.StartNew();
        var timer = new Timer { Interval = 50 };
        timer.Tick += delegate {
            // The medium launcher cannot terminate an elevated child. Bound
            // its lifetime and honor an owned stop marker for every exit path.
            if (!Directory.Exists(root) || File.Exists(Path.Combine(root, "fixture-stop")) || lifetime.Elapsed.TotalSeconds > 120) {
                form.Close(); return;
            }
            var state = new {
                pid = Process.GetCurrentProcess().Id, elevated = elevated,
                windows = new[] { new { hwnd = form.Handle.ToInt64(), text = editor.Text } }
            };
            try { File.WriteAllText(Path.Combine(root, "state.json"), json.Serialize(state)); }
            catch (IOException) { /* Reader retries a later sample. */ }
        };
        timer.Start();
        Application.Run(form);
        timer.Dispose();
        if (Directory.Exists(root)) File.WriteAllText(Path.Combine(root, "fixture-closed"), "closed");
    }
}
