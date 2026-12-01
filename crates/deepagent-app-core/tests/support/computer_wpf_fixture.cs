// Owned WPF compatibility target. No global input injection or foreground activation.
using System;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Web.Script.Serialization;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Interop;
using System.Windows.Threading;

[assembly: AssemblyTitle("Native acceptance fixture")]
[assembly: AssemblyProduct("Native acceptance fixture")]
[assembly: AssemblyVersion("1.0.0.0")]

static class Program
{
    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int x; public int y; }
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);

    [STAThread]
    static void Main(string[] args)
    {
        string root = Path.GetFullPath(args[0]);
        var app = new Application();
        var editor = new TextBox { Text = "wpf-seed", AcceptsReturn = true, Margin = new Thickness(16) };
        AutomationProperties.SetName(editor, "Synthetic WPF editor");
        var window = new Window {
            Title = "Cua acceptance - WPF background refusal", Content = editor,
            Width = 430, Height = 280, Left = 50, Top = 90, ShowActivated = false
        };
        int changes = 0, keys = 0, activations = 0;
        window.Activated += delegate { activations++; };
        editor.TextChanged += delegate { changes++; };
        window.PreviewKeyDown += delegate { keys++; };
        var json = new JavaScriptSerializer();
        var timer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(50) };
        timer.Tick += delegate {
            Point cursor; GetCursorPos(out cursor);
            var state = new {
                windows = new[] { new {
                    hwnd = new WindowInteropHelper(window).Handle.ToInt64(),
                    text = editor.Text, changes = changes, keys = keys, activations = activations
                } },
                foreground = GetForegroundWindow().ToInt64(), cursor = new[] { cursor.x, cursor.y }
            };
            try { File.WriteAllText(Path.Combine(root, "state.json"), json.Serialize(state)); }
            catch (IOException) { /* Reader retries the next sample. */ }
        };
        window.Show();
        timer.Start();
        app.Run();
    }
}
