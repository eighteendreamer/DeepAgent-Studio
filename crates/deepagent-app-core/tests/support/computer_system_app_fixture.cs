// Opt-in system app acceptance. Only a newly created process is observed/terminated.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Reflection;
using System.Runtime.InteropServices;
using System.Threading;
using System.Web.Script.Serialization;
using System.Windows.Automation;

[assembly: AssemblyTitle("Native system application acceptance fixture")]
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
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool ShowWindowAsync(IntPtr window, int command);
    [StructLayout(LayoutKind.Sequential)]
    struct GuiThreadInfo {
        public uint size, flags;
        public IntPtr active, focus, capture, menuOwner, moveSize, caret;
        public int left, top, right, bottom;
    }
    [DllImport("user32.dll", SetLastError=true)] static extern bool GetGUIThreadInfo(uint thread, ref GuiThreadInfo info);
    [DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr wparam, IntPtr lparam,
        uint flags, uint timeout, out UIntPtr result);
    [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
    static extern bool QueryFullProcessImageName(IntPtr process, uint flags, System.Text.StringBuilder path, ref uint size);

    static string ProcessImage(Process process)
    {
        var path = new System.Text.StringBuilder(32768);
        uint size = (uint)path.Capacity;
        if (!QueryFullProcessImageName(process.Handle, 0, path, ref size))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return path.ToString();
    }

    static Process LaunchClassicNotepad(string root, string seed)
    {
        string system = Environment.GetFolderPath(Environment.SpecialFolder.System);
        string executable = Path.Combine(root, "notepad.exe");
        // System32's real classic image is redirected by exact-path IFEO filters
        // on this host. Refuse a global redirect/debugger before copying it.
        using (var key = Microsoft.Win32.Registry.LocalMachine.OpenSubKey(
            @"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\notepad.exe")) {
            if (key != null) {
                if (!String.IsNullOrEmpty(Convert.ToString(key.GetValue("Debugger", ""))) ||
                    Convert.ToInt32(key.GetValue("AppExecutionAliasRedirect", 0)) != 0)
                    throw new InvalidOperationException("global Notepad launch redirection is unsupported by this fixture");
                if (Convert.ToInt32(key.GetValue("UseFilter", 0)) != 1)
                    throw new InvalidOperationException("Notepad isolation requires path-filtered IFEO");
                foreach (string name in key.GetSubKeyNames()) using (var filter = key.OpenSubKey(name)) {
                    if (String.Equals(Convert.ToString(filter.GetValue("FilterFullPath", "")), executable, StringComparison.OrdinalIgnoreCase))
                        throw new InvalidOperationException("test executable matches a Notepad redirect filter");
                }
            }
        }
        File.Copy(Path.Combine(system, "notepad.exe"), executable);
        foreach (string language in new[] { "zh-CN", "en-US" }) {
            string resource = Path.Combine(system, language, "notepad.exe.mui");
            if (!File.Exists(resource)) continue;
            Directory.CreateDirectory(Path.Combine(root, language));
            File.Copy(resource, Path.Combine(root, language, "notepad.exe.mui"));
        }
        string document = Path.Combine(root, "p2-synthetic.txt");
        File.WriteAllText(document, seed, new System.Text.UTF8Encoding(true));
        return Process.Start(new ProcessStartInfo {
            FileName = executable, Arguments = "\"" + document + "\"",
            UseShellExecute = false, WindowStyle = ProcessWindowStyle.Hidden
        });
    }

    static object EditorRow(IntPtr hwnd, AutomationElementCollection peers, string seed, ref bool caretReady)
    {
        foreach (AutomationElement peer in peers) {
            if (peer.Current.ControlType != ControlType.Edit && peer.Current.ControlType != ControlType.Document) continue;
            object pattern;
            string text;
            if (peer.TryGetCurrentPattern(ValuePattern.Pattern, out pattern)) text = ((ValuePattern)pattern).Current.Value;
            else if (peer.TryGetCurrentPattern(TextPattern.Pattern, out pattern)) text = ((TextPattern)pattern).DocumentRange.GetText(-1);
            else continue;
            if (!caretReady) {
                if (text != seed) continue;
                // TextPatternRange.Select can focus/activate this real provider.
                // Initialize only the known classic Edit's selection via EM_SETSEL;
                // no SetFocus, thread attachment or physical input is involved.
                if (peer.Current.ClassName != "Edit" || peer.Current.NativeWindowHandle == 0)
                    throw new InvalidOperationException("fixture requires an exact classic Edit HWND");
                UIntPtr result;
                if (SendMessageTimeout(new IntPtr(peer.Current.NativeWindowHandle), 0x00B1,
                    new IntPtr(seed.Length), new IntPtr(seed.Length), 3, 500, out result) == IntPtr.Zero)
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
                caretReady = true;
            }
            uint owner;
            uint thread = GetWindowThreadProcessId(hwnd, out owner);
            var queue = new GuiThreadInfo { size = (uint)Marshal.SizeOf(typeof(GuiThreadInfo)) };
            if (!GetGUIThreadInfo(thread, ref queue))
                throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
            return new { hwnd = hwnd.ToInt64(), foreground_window = hwnd.ToInt64(), text = text,
                editor_name = peer.Current.Name, editor_id = peer.Current.AutomationId, editor_class = peer.Current.ClassName,
                editor_hwnd = peer.Current.NativeWindowHandle, focused_hwnd = queue.focus.ToInt64() };
        }
        return null;
    }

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
        System.Windows.Forms.Form backgroundWitness = null;
        bool backgroundReady = false;
        try {
            bool notepad = args[1].StartsWith("notepad-classic", StringComparison.Ordinal);
            string seed = args[1] == "notepad-classic-seeded" ? "p2-seed:" : "";
            bool caretReady = false;
            uint pid;
            if (notepad) {
                owned = LaunchClassicNotepad(root, seed);
                pid = (uint)owned.Id;
                if (!String.Equals(ProcessImage(owned), Path.Combine(root, "notepad.exe"), StringComparison.OrdinalIgnoreCase))
                    throw new InvalidOperationException("classic Notepad activation escaped the test root");
            } else {
            // Identity, absence and creation-time checks precede any observation/input.
            foreach (var process in Process.GetProcessesByName("CalculatorApp")) {
                process.Dispose();
                throw new InvalidOperationException("existing Calculator: close it before opt-in acceptance");
            }
            DateTime started = DateTime.UtcNow;
            manager = Activator.CreateInstance(Type.GetTypeFromCLSID(new Guid("45ba127d-10a8-46ea-8ab7-56ea9078943c")));
            ((ActivationManager)manager).ActivateApplication("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "", 0, out pid);
            var candidate = Process.GetProcessById((int)pid);
            // Retain the OS handle so cleanup cannot target a reused numeric PID.
            IntPtr handle = candidate.Handle;
            string calculatorExecutable = ProcessImage(candidate);
            if (candidate.StartTime.ToUniversalTime() < started ||
                !String.Equals(Path.GetFileName(calculatorExecutable), "CalculatorApp.exe", StringComparison.OrdinalIgnoreCase) ||
                calculatorExecutable.IndexOf("Microsoft.WindowsCalculator_", StringComparison.OrdinalIgnoreCase) < 0) {
                candidate.Dispose();
                throw new InvalidOperationException("activation did not create a new packaged Calculator process");
            }
            owned = candidate;
            }
            string executable = ProcessImage(owned);
            var json = new JavaScriptSerializer();
            var lifetime = Stopwatch.StartNew();
            while (Directory.Exists(root) && !File.Exists(Path.Combine(root, "fixture-stop")) &&
                lifetime.Elapsed.TotalSeconds < 120 && !owned.HasExited) {
                System.Windows.Forms.Application.DoEvents();
                try {
                    var rows = new List<object>();
                    // UWP's top-level HWND may belong to ApplicationFrameHost.
                    // Resolve by native child ownership before reading any UIA tree.
                    foreach (IntPtr hwnd in OwnedWindows(pid)) {
                        if (notepad) {
                            var appClass = new System.Text.StringBuilder(256);
                            GetClassName(hwnd, appClass, appClass.Capacity);
                            if (appClass.ToString() != "Notepad") continue;
                        }
                        if (notepad && !IsWindowVisible(hwnd)) {
                            // SW_SHOWNOACTIVATE: make only the new test window visible.
                            ShowWindowAsync(hwnd, 4); continue;
                        }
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
                        if (notepad) {
                            var editor = EditorRow(hwnd, peers, seed, ref caretReady);
                            if (editor != null) rows.Add(editor);
                            continue;
                        }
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
                        if (notepad && !backgroundReady) {
                            // Classic Notepad may activate itself even when started
                            // hidden. Establish a background precondition explicitly
                            // before publishing readiness, using only our own window.
                            if (OwnedWindows(pid).Contains(GetForegroundWindow())) {
                                backgroundWitness = new System.Windows.Forms.Form {
                                    Text = "P2 background input witness",
                                    ShowInTaskbar = false,
                                    Width = 280, Height = 100
                                };
                                backgroundWitness.Show();
                                backgroundWitness.Activate();
                                System.Windows.Forms.Application.DoEvents();
                            }
                            if (OwnedWindows(pid).Contains(GetForegroundWindow()))
                                throw new InvalidOperationException("could not establish the owned background witness");
                            // One-time setup only: never hide later Driver activation.
                            backgroundReady = true;
                        }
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
            if (backgroundWitness != null) backgroundWitness.Dispose();
            if (owned != null) {
                if (!owned.HasExited) { owned.Kill(); owned.WaitForExit(5000); }
                owned.Dispose();
                if (Directory.Exists(root)) File.WriteAllText(Path.Combine(root, "fixture-closed"), "closed");
            }
            if (manager != null) Marshal.ReleaseComObject(manager);
        }
    }
}
