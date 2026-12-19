using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

public sealed class LawKbWindowObservation
{
    public int ProcessId { get; set; }
    public string ProcessName { get; set; }
    public string ClassName { get; set; }
    public string Title { get; set; }
    public long Handle { get; set; }
}

public static class LawKbPeInspector
{
    public static int GetSubsystem(string path)
    {
        using (var stream = File.OpenRead(path))
        using (var reader = new BinaryReader(stream))
        {
            if (reader.ReadUInt16() != 0x5A4D)
            {
                throw new InvalidDataException("missing MZ header");
            }
            stream.Position = 0x3C;
            int peOffset = reader.ReadInt32();
            stream.Position = peOffset;
            if (reader.ReadUInt32() != 0x00004550)
            {
                throw new InvalidDataException("missing PE signature");
            }
            stream.Position = peOffset + 24 + 68;
            return reader.ReadUInt16();
        }
    }
}

public sealed class LawKbWindowProbe : IDisposable
{
    private const uint TH32CS_SNAPPROCESS = 0x00000002;
    private const uint PROCESS_QUERY_LIMITED_INFORMATION = 0x1000;
    private static readonly IntPtr INVALID_HANDLE_VALUE = new IntPtr(-1);
    private readonly string _installRoot;
    private readonly List<LawKbWindowObservation> _observations =
        new List<LawKbWindowObservation>();
    private readonly HashSet<string> _seen = new HashSet<string>();
    private readonly object _gate = new object();
    private readonly Thread _thread;
    private volatile bool _stopping;

    public LawKbWindowProbe(string installRoot)
    {
        _installRoot = Path.GetFullPath(installRoot).TrimEnd('\\') + "\\";
        _thread = new Thread(Run);
        _thread.IsBackground = true;
    }

    public void Start()
    {
        _thread.Start();
    }

    public LawKbWindowObservation[] Snapshot()
    {
        lock (_gate)
        {
            return _observations.ToArray();
        }
    }

    public void Dispose()
    {
        _stopping = true;
        if (_thread.IsAlive)
        {
            _thread.Join(3000);
        }
    }

    private void Run()
    {
        while (!_stopping)
        {
            try
            {
                Poll();
            }
            catch
            {
                // A transient process can exit between snapshots. The next poll
                // observes the stable process state.
            }
            Thread.Sleep(20);
        }
    }

    private void Poll()
    {
        var processes = SnapshotProcesses();
        var direct = new HashSet<int>();
        foreach (var process in processes.Values)
        {
            if (!IsLawKbExecutable(process.Name))
            {
                continue;
            }
            string path = TryGetProcessPath(process.ProcessId);
            if (path != null &&
                Path.GetFullPath(path).StartsWith(_installRoot, StringComparison.OrdinalIgnoreCase))
            {
                direct.Add(process.ProcessId);
            }
        }
        if (direct.Count == 0)
        {
            return;
        }

        var watched = new HashSet<int>(direct);
        foreach (var process in processes.Values)
        {
            if (IsConsoleHost(process.Name) &&
                IsDescendant(process.ProcessId, direct, processes))
            {
                watched.Add(process.ProcessId);
            }
        }

        EnumWindows(delegate(IntPtr handle, IntPtr state)
        {
            if (!IsWindowVisible(handle))
            {
                return true;
            }
            uint owner;
            GetWindowThreadProcessId(handle, out owner);
            int processId = unchecked((int)owner);
            if (!watched.Contains(processId))
            {
                return true;
            }
            string key = processId.ToString() + "|" + handle.ToInt64().ToString();
            lock (_gate)
            {
                if (_seen.Add(key))
                {
                    ProcessInfo info;
                    processes.TryGetValue(processId, out info);
                    _observations.Add(new LawKbWindowObservation
                    {
                        ProcessId = processId,
                        ProcessName = info == null ? "" : info.Name,
                        ClassName = ReadClassName(handle),
                        Title = ReadWindowText(handle),
                        Handle = handle.ToInt64()
                    });
                }
            }
            return true;
        }, IntPtr.Zero);
    }

    private static bool IsDescendant(
        int processId,
        HashSet<int> ancestors,
        Dictionary<int, ProcessInfo> processes)
    {
        int current = processId;
        for (int depth = 0; depth < 12; depth++)
        {
            ProcessInfo info;
            if (!processes.TryGetValue(current, out info))
            {
                return false;
            }
            if (ancestors.Contains(info.ParentProcessId))
            {
                return true;
            }
            if (info.ParentProcessId == 0 || info.ParentProcessId == current)
            {
                return false;
            }
            current = info.ParentProcessId;
        }
        return false;
    }

    private static bool IsLawKbExecutable(string name)
    {
        return name.Equals("lawkb-cli.exe", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("lawkb-worker.exe", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("lawkb-desktop.exe", StringComparison.OrdinalIgnoreCase);
    }

    private static bool IsConsoleHost(string name)
    {
        return name.Equals("conhost.exe", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("openconsole.exe", StringComparison.OrdinalIgnoreCase) ||
               name.Equals("windowsterminal.exe", StringComparison.OrdinalIgnoreCase);
    }

    private static Dictionary<int, ProcessInfo> SnapshotProcesses()
    {
        var result = new Dictionary<int, ProcessInfo>();
        IntPtr snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if (snapshot == INVALID_HANDLE_VALUE)
        {
            return result;
        }
        try
        {
            var entry = new PROCESSENTRY32();
            entry.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32));
            if (!Process32FirstW(snapshot, ref entry))
            {
                return result;
            }
            do
            {
                int processId = unchecked((int)entry.th32ProcessID);
                result[processId] = new ProcessInfo
                {
                    ProcessId = processId,
                    ParentProcessId = unchecked((int)entry.th32ParentProcessID),
                    Name = entry.szExeFile ?? ""
                };
                entry.dwSize = (uint)Marshal.SizeOf(typeof(PROCESSENTRY32));
            }
            while (Process32NextW(snapshot, ref entry));
        }
        finally
        {
            CloseHandle(snapshot);
        }
        return result;
    }

    private static string TryGetProcessPath(int processId)
    {
        IntPtr handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, processId);
        if (handle == IntPtr.Zero)
        {
            return null;
        }
        try
        {
            var builder = new StringBuilder(32768);
            int length = builder.Capacity;
            if (!QueryFullProcessImageNameW(handle, 0, builder, ref length))
            {
                return null;
            }
            return builder.ToString(0, length);
        }
        finally
        {
            CloseHandle(handle);
        }
    }

    private static string ReadClassName(IntPtr handle)
    {
        var builder = new StringBuilder(256);
        int length = GetClassNameW(handle, builder, builder.Capacity);
        return length <= 0 ? "" : builder.ToString(0, length);
    }

    private static string ReadWindowText(IntPtr handle)
    {
        var builder = new StringBuilder(512);
        int length = GetWindowTextW(handle, builder, builder.Capacity);
        return length <= 0 ? "" : builder.ToString(0, length);
    }

    private sealed class ProcessInfo
    {
        public int ProcessId;
        public int ParentProcessId;
        public string Name;
    }

    private delegate bool EnumWindowsProc(IntPtr handle, IntPtr state);

    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    private struct PROCESSENTRY32
    {
        public uint dwSize;
        public uint cntUsage;
        public uint th32ProcessID;
        public IntPtr th32DefaultHeapID;
        public uint th32ModuleID;
        public uint cntThreads;
        public uint th32ParentProcessID;
        public int pcPriClassBase;
        public uint dwFlags;
        [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
        public string szExeFile;
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr CreateToolhelp32Snapshot(uint flags, uint processId);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool Process32FirstW(IntPtr snapshot, ref PROCESSENTRY32 entry);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool Process32NextW(IntPtr snapshot, ref PROCESSENTRY32 entry);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern IntPtr OpenProcess(uint access, bool inheritHandle, int processId);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool QueryFullProcessImageNameW(
        IntPtr process,
        uint flags,
        StringBuilder exeName,
        ref int size);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CloseHandle(IntPtr handle);

    [DllImport("user32.dll")]
    private static extern bool EnumWindows(EnumWindowsProc callback, IntPtr state);

    [DllImport("user32.dll")]
    private static extern bool IsWindowVisible(IntPtr handle);

    [DllImport("user32.dll")]
    private static extern uint GetWindowThreadProcessId(IntPtr handle, out uint processId);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassNameW(
        IntPtr handle,
        StringBuilder className,
        int capacity);

    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowTextW(
        IntPtr handle,
        StringBuilder text,
        int capacity);
}
