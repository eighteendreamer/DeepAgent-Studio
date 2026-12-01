// Opt-in real Calculator acceptance. Never attaches to an existing Calculator.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Automation;

[assembly: AssemblyTitle("Native calculator acceptance fixture")]
[assembly: AssemblyProduct("Native acceptance fixture")]
[assembly: AssemblyVersion("1.0.0.0")]

static class Program
{
    // Windows SDK IApplicationActivationManager vtable; only ActivateApplication is used.
    [ComImport, Guid("2e941141-7f97-4756-ba1d-9decde894a3d"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ActivationManager
    {
        void ActivateApplication([MarshalAs(UnmanagedType.LPWStr)] string id,
            [MarshalAs(UnmanagedType.LPWStr)] string arguments, uint options, out uint pid);
    }
    [DllImport("user32.dll")] static extern IntPtr GetForegroundWindow();
    delegate bool WindowVisitor(IntPtr window, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumWindows(WindowVisitor visitor, IntPtr context);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr parent, WindowVisitor visitor, IntPtr context);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr window, System.Text.StringBuilder name, int capacity);

    static List<IntPtr> OwnedWindows(uint pid)
    {
        var found = new List<IntPtr>();
        EnumWindows(delegate(IntPtr window, IntPtr context) {
            uint owner; GetWindowThreadProcessId(window, out owner);
            bool matches = owner == pid;
            if (!matches) EnumChildWindows(window, delegate(IntPtr child, IntPtr unused) {
                uint childOwner; GetWindowThreadProcessId(child, out childOwner);
                if (childOwner == pid) matches = true;
                return !matches;
            }, IntPtr.Zero);
            if (matches) found.Add(window);
            return true;
        }, IntPtr.Zero);
        return found;
    }

    [STAThread]
    static void Main(string[] args)
    {
        string root = Path.GetFullPath(args[0]);
        Process owned = null;
        object manager = null;
        try {
            // Identity, absence and creation-time checks precede any observation/input.
            foreach (var process in Process.GetProcessesByName("CalculatorApp")) {
                process.Dispose();
                throw new InvalidOperationException("existing Calculator: close it before opt-in acceptance");
            }
            DateTime started = DateTime.UtcNow;
            manager = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("45ba127d-10a8-46ea-8ab7-56ea9078943c")));
            uint pid;
            ((ActivationManager)manager).ActivateApplication("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "", 0, out pid);
            var candidate = Process.GetProcessById((int)pid);
            // Retain the OS handle so cleanup cannot target a reused numeric PID.
            IntPtr handle = candidate.Handle;
            string executable = candidate.MainModule.FileName;
            if (candidate.StartTime.ToUniversalTime() < started ||
                !String.Equals(Path.GetFileName(executable), "CalculatorApp.exe", StringComparison.OrdinalIgnoreCase) ||
                executable.IndexOf("Microsoft.WindowsCalculator_", StringComparison.OrdinalIgnoreCase) < 0) {
                candidate.Dispose();
                throw new InvalidOperationException("activation did not create a new packaged Calculator process");
            }
            owned = candidate;
            var json = new JavaScriptSerializer();
            var lifetime = Stopwatch.StartNew();
            while (Directory.Exists(root) && !File.Exists(Path.Combine(root, "fixture-stop")) &&
                lifetime.Elapsed.TotalSeconds < 120 && !owned.HasExited) {
                try {
                    var rows = new List<object>();
                    // UWP's top-level HWND may belong to ApplicationFrameHost.
                    // Resolve by native child ownership before reading any UIA tree.
                    foreach (IntPtr hwnd in OwnedWindows(pid)) {
                        var window = AutomationElement.FromHandle(hwnd);
                        IntPtr content = hwnd;
                        uint owner; GetWindowThreadProcessId(hwnd, out owner);
                        if (owner != pid) EnumChildWindows(hwnd, delegate(IntPtr child, IntPtr unused) {
                            uint childOwner; GetWindowThreadProcessId(child, out childOwner);
                            var className = new System.Text.StringBuilder(256);
                            GetClassName(child, className, className.Capacity);
                            if (childOwner == pid && className.ToString() == "Windows.UI.Core.CoreWindow") {
                                content = child; return false;
                            }
                            return true;
                        }, IntPtr.Zero);
                        var buttons = new Dictionary<string, string>();
                        var peers = window.FindAll(TreeScope.Descendants, Condition.TrueCondition);
                        string result = "";
                        foreach (AutomationElement peer in peers) {
                            string id = peer.Current.AutomationId;
                            if (peer.Current.ControlType == ControlType.Button && !String.IsNullOrEmpty(id))
                                buttons[id] = peer.Current.Name;
                            if (id == "CalculatorResults") result = peer.Current.Name;
                        }
                        // Ignore startup/splash/hidden helper HWNDs. Their presence
                        // does not establish that the calculator is ready for input.
                        if (buttons.ContainsKey("clearButton") && !String.IsNullOrEmpty(result))
                            rows.Add(new { hwnd = content.ToInt64(), foreground_window = hwnd.ToInt64(), buttons = buttons, result = result });
                    }
                    if (rows.Count > 0) {
                        var state = new { pid = pid, executable = executable, windows = rows,
                            foreground = GetForegroundWindow().ToInt64() };
                        File.WriteAllText(Path.Combine(root, "state.json"), json.Serialize(state));
                    }
                } catch (ElementNotAvailableException) { /* Retry the owned app's next frame. */ }
                  catch (IOException) { /* Reader retries a complete sample. */ }
                Thread.Sleep(50);
            }
        } catch (Exception error) {
            File.WriteAllText(Path.Combine(root, "fixture-launch-error"), error.ToString());
        } finally {
            if (owned != null) {
                if (!owned.HasExited) { owned.Kill(); owned.WaitForExit(5000); }
                owned.Dispose();
                if (Directory.Exists(root)) File.WriteAllText(Path.Combine(root, "fixture-closed"), "closed");
            }
            if (manager != null) Marshal.ReleaseComObject(manager);
        }
    }
}
