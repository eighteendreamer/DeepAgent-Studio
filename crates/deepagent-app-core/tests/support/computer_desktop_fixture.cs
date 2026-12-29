// Owned native UI test target, never shipped. Cua is the only input driver.
using System;
using System.Drawing;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Web.Script.Serialization;
using System.Windows.Forms;

[assembly: AssemblyTitle("Native acceptance fixture")]
[assembly: AssemblyProduct("Native acceptance fixture")]
[assembly: AssemblyVersion("1.0.0.0")]

sealed class ProbeEditor : TextBox
{
    public string BlockWriteMarker;
    public int WriteDispatches;
    public bool RejectSetValue;
    public int InputDispatches;
    protected override void WndProc(ref Message message)
    {
        if (message.Msg == 0x0100 || message.Msg == 0x0101 || message.Msg == 0x0102) InputDispatches++;
        if (message.Msg == 0x000C) WriteDispatches++; // Native write oracle.
        if (message.Msg == 0x000C && RejectSetValue) return;
        if (message.Msg == 0x000C && BlockWriteMarker != null) { // WM_SETTEXT
            string marker = BlockWriteMarker; BlockWriteMarker = null;
            File.WriteAllText(marker, "input-dispatched");
            System.Threading.Thread.Sleep(8000);
        }
        base.WndProc(ref message);
    }
}

sealed class TestWindow : Form
{
    public readonly ProbeEditor Editor;
    public readonly Label Result;
    public readonly Button Calculate;
    public readonly Panel PixelMarker;
    public int Clicks;
    public string BlockMarker;
    public int InputDispatches;
    protected override bool ShowWithoutActivation { get { return true; } }
    protected override void WndProc(ref Message message)
    {
        if (message.Msg == 0x0100 || message.Msg == 0x0101 || message.Msg == 0x0102) InputDispatches++;
        if (message.Msg == 0x003D && BlockMarker != null) { // WM_GETOBJECT
            string marker = BlockMarker; BlockMarker = null;
            File.WriteAllText(marker, "entered");
            System.Threading.Thread.Sleep(8000); // Bounded unresponsive UIA target.
        }
        base.WndProc(ref message);
    }

    public TestWindow(int index)
    {
        Text = "Cua acceptance - identical title";
        StartPosition = FormStartPosition.Manual;
        Location = new Point(40 + index * 460, 90);
        ClientSize = new Size(430, 260);
        Editor = new ProbeEditor {
            Name = "editor", AccessibleName = "Synthetic editor", Multiline = true,
            AcceptsReturn = true, ScrollBars = ScrollBars.Vertical,
            Bounds = new Rectangle(15, 15, 395, 135), Text = "seed-" + index
        };
        Calculate = new Button {
            Name = "calculate", AccessibleName = "Calculate 18 plus 24",
            Text = "18 + 24", Bounds = new Rectangle(15, 170, 160, 36)
        };
        Result = new Label { Text = "Pending", Bounds = new Rectangle(190, 175, 180, 30) };
        PixelMarker = new Panel { BackColor = Color.Magenta, Bounds = new Rectangle(350, 210, 35, 25) };
        Calculate.Click += delegate { Clicks++; Result.Text = (18 + 24).ToString(); };
        Controls.Add(Editor); Controls.Add(Calculate); Controls.Add(Result); Controls.Add(PixelMarker);
    }
}

static class Program
{
    [StructLayout(LayoutKind.Sequential)]
    struct Point { public int x; public int y; }
    [StructLayout(LayoutKind.Sequential)]
    struct Rect { public int left; public int top; public int right; public int bottom; }
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] static extern IntPtr GetFocus();
    [DllImport("user32.dll")] static extern IntPtr SetFocus(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetCursorPos(out Point point);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr hwnd, out Rect rect);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr hwnd);
    [DllImport("dwmapi.dll")] static extern int DwmGetWindowAttribute(IntPtr hwnd, int attribute, out Rect rect, int size);

    static object PhysicalGeometry(TestWindow window)
    {
        if (window.IsDisposed) return null;
        IntPtr previous = SetThreadDpiAwarenessContext(new IntPtr(-4));
        if (previous == IntPtr.Zero) throw new InvalidOperationException("physical geometry context unavailable");
        try {
            Rect bounds, frame, button, marker;
            if (!GetWindowRect(window.Handle, out bounds) ||
                !GetWindowRect(window.Calculate.Handle, out button) ||
                !GetWindowRect(window.PixelMarker.Handle, out marker))
                throw new InvalidOperationException("physical window geometry unavailable");
            // Match the declared capture frame: visible DWM bounds, inset one
            // physical pixel. Child centers come directly from OS geometry,
            // independently of Driver output and WinForms logical scaling.
            if (DwmGetWindowAttribute(window.Handle, 9, out frame, Marshal.SizeOf(typeof(Rect))) == 0 &&
                frame.left + 1 >= bounds.left && frame.top + 1 >= bounds.top &&
                frame.right - 1 <= bounds.right && frame.bottom - 1 <= bounds.bottom &&
                frame.right - frame.left > 2 && frame.bottom - frame.top > 2) {
                bounds.left = frame.left + 1; bounds.top = frame.top + 1;
                bounds.right = frame.right - 1; bounds.bottom = frame.bottom - 1;
            }
            return new {
                bounds = new { x = bounds.left, y = bounds.top, width = bounds.right - bounds.left, height = bounds.bottom - bounds.top },
                button = new { x = (button.left + button.right - 1) / 2.0, y = (button.top + button.bottom - 1) / 2.0 },
                marker = new { x = (marker.left + marker.right - 1) / 2.0, y = (marker.top + marker.bottom - 1) / 2.0 }
            };
        } finally { SetThreadDpiAwarenessContext(previous); }
    }

    [STAThread]
    static void Main(string[] args)
    {
        // Only files below the fresh directory supplied by this test are used.
        string root = Path.GetFullPath(args[0]);
        string dpiMode = args.Length > 1 ? args[1] : "legacy";
        int dpiContext;
        switch (dpiMode) {
            case "legacy": dpiContext = 0; break;
            case "system": dpiContext = -2; break;
            case "permonitor": dpiContext = -3; break;
            case "aware": dpiContext = -4; break;
            default: throw new ArgumentException("unknown fixture DPI mode");
        }
        if (dpiContext != 0 && !SetProcessDpiAwarenessContext(new IntPtr(dpiContext)))
            throw new InvalidOperationException("fixture could not enter requested DPI awareness");
        Application.EnableVisualStyles();
        var windows = new[] { new TestWindow(0), new TestWindow(1) };
        var context = new ApplicationContext();
        foreach (var window in windows) window.Show();
        var cover = new TestWindow(2);
        cover.Text = "Synthetic occluder";
        cover.PixelMarker.BackColor = Color.Cyan;
        cover.Location = windows[0].Location;
        cover.ClientSize = windows[0].ClientSize;
        var json = new JavaScriptSerializer();
        string applied = "";
        bool unfocusedEditor = false;
        var timer = new Timer { Interval = 50 };
        timer.Tick += delegate {
            string[] commands = Directory.GetFiles(root, "command-*.txt");
            Array.Sort(commands, StringComparer.Ordinal);
            if (commands.Length > 0) {
                string command = File.ReadAllText(commands[commands.Length - 1]);
                if (command != applied) {
                    var parts = command.Split(':');
                    int index = Int32.Parse(parts[1]);
                    if (parts[0] == "minimize") windows[index].WindowState = FormWindowState.Minimized;
                    else if (parts[0] == "activate") windows[index].Activate();
                    else if (parts[0] == "restore") windows[index].WindowState = FormWindowState.Normal;
                    else if (parts[0] == "close") windows[index].Close();
                    else if (parts[0] == "cover") {
                        cover.Bounds = windows[index].Bounds;
                        cover.Show();
                    }
                    else if (parts[0] == "uncover") cover.Hide();
                    else if (parts[0] == "block") windows[index].BlockMarker = Path.Combine(root, "blocked");
                    else if (parts[0] == "block-input") windows[index].Editor.BlockWriteMarker = Path.Combine(root, "blocked");
                    else if (parts[0] == "unfocus-editor") {
                        windows[index].Editor.Select(windows[index].Editor.TextLength, 0);
                        windows[index].Editor.RejectSetValue = true;
                        unfocusedEditor = true;
                    }
                    else if (parts[0] == "monitor") {
                        var bounds = Screen.AllScreens[Int32.Parse(parts[2])].WorkingArea;
                        windows[index].Location = new System.Drawing.Point(bounds.Left + 25, bounds.Top + 80);
                    }
                    applied = command;
                }
            }
            if (unfocusedEditor) SetFocus(IntPtr.Zero); // This fixture's GUI thread only.
            Point cursor; GetCursorPos(out cursor);
            var rows = new object[windows.Length];
            for (int i = 0; i < windows.Length; i++) {
                var window = windows[i];
                Rectangle button = window.IsDisposed ? Rectangle.Empty : window.Calculate.RectangleToScreen(window.Calculate.ClientRectangle);
                Rectangle marker = window.IsDisposed ? Rectangle.Empty : window.PixelMarker.RectangleToScreen(window.PixelMarker.ClientRectangle);
                rows[i] = new { hwnd = window.IsDisposed ? 0 : window.Handle.ToInt64(),
                    text = window.Editor.IsDisposed ? "" : window.Editor.Text,
                    result = window.Result.IsDisposed ? "" : window.Result.Text,
                    clicks = window.Clicks, writes = window.Editor.WriteDispatches, minimized = window.WindowState == FormWindowState.Minimized,
                    focused_hwnd = unfocusedEditor ? (long?)GetFocus().ToInt64() : null,
                    native_inputs = unfocusedEditor ? (int?)(window.InputDispatches + window.Editor.InputDispatches) : null,
                    closed = window.IsDisposed,
                    window_dpi = window.IsDisposed ? 0 : GetDpiForWindow(window.Handle),
                    physical = PhysicalGeometry(window),
                    bounds = new { x = window.Left, y = window.Top, width = window.Width, height = window.Height },
                    button = new { x = button.Left + button.Width / 2, y = button.Top + button.Height / 2 },
                    marker = new { x = marker.Left + marker.Width / 2, y = marker.Top + marker.Height / 2 }
                };
            }
            float dpi;
            using (var graphics = windows[1].CreateGraphics()) dpi = graphics.DpiX;
            string state = json.Serialize(new {
                pid = System.Diagnostics.Process.GetCurrentProcess().Id,
                windows = rows, applied = applied,
                foreground = GetForegroundWindow().ToInt64(), cursor = new[] { cursor.x, cursor.y },
                dpi = dpi, monitors = Screen.AllScreens.Length
            });
            try { File.WriteAllText(Path.Combine(root, "state.json"), state); }
            catch (IOException) { /* Reader retries the next atomic logical sample. */ }
        };
        timer.Start();
        Application.Run(context);
        timer.Dispose();
    }
}
