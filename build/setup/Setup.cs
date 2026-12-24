// AntigravityAutoResume-Setup-v<version>.exe, and the advanced edition's AntigravityAutoResume-Advanced-Setup-v<version>.exe:
// the release's ZIP in one file that installs when it is double-clicked, with nothing to unzip first.
//
// It carries one thing, its edition's release archive, byte for byte, as a managed resource, with the archive's
// SHA-256 as a constant beside it (build/make_setup.py compiles both in). When it starts it
//   1. takes DLLs from System32 alone, or stops. It is downloaded and started from Downloads, where anything
//      else downloaded lies too, and Windows looks for a DLL that is not one of its KnownDLLs in a program's own
//      folder first: codex-compat-reporter 1.4.0 loaded bcrypt, CRYPTSP, CRYPTBASE and profapi from there;
//   2. stops when a <program>.config is beside it. .NET reads one before Main, and this program never comes
//      with one, so it is someone else's file;
//   3. checks the carried bytes against the constant, and stops on any difference;
//   4. makes a folder of its own in the user's temporary folder - a new name, created new, refused when it is
//      already there, a junction included, and held open so it cannot be swapped while it is used - and unpacks
//      the archive into it, refusing any entry that would land anywhere else. A long temporary folder does not
//      stop it: the files are written by their \\?\ names, which have no 260-character limit;
//   5. runs that archive's own Install.cmd by its full path, in that folder, with the arguments given here passed
//      on, and with no window of its own (CREATE_NO_WINDOW): what it prints is passed on to this program's own
//      output, byte for byte, or read line by line by the window below;
//   6. removes the folder, and ends with Install.cmd's exit code.
// Double-clicked it is a window (v0.6.16, SetupWindow, gui/InstallerWindow.cs): the product's own installer
// window, which says what it installs, asks what Install.cmd would ask - and only that - and shows how far
// install.ps1 is from the lines it prints, then whether it finished and with which code, and its log. It is a
// Windows program, so no console window opens at all; the window answers for Install.cmd, which it runs with
// -Silent. What the window hears, and the code it ends with, also go into a fresh
// %TEMP%\AntigravityAutoResume-Setup.log on every windowed run (SetupLog). With -Silent on its own command line
// (winget, a script) there is no window, no log and nothing is asked: it does what it did before v0.6.16, and ends
// with the same exit codes.
// No network, no administrator rights (its manifest asks for none) and no Python of its own: the archive
// carries the Python the installer uses.
//
// The digest shows the carried bytes are the ones the build put in, so a damaged download or disk is caught -
// not who made them: whoever could change the archive could change the constant too. Who made them is what the
// release's build provenance attestation says (docs/VERIFY.md).
//
// Two hooks, for tests/test_setup.py, and neither starts anything: --loaded-modules does steps 1 to 4 and 6 and
// prints, as a JSON array, the path of every module this process has loaded; --unpack-into <name> does steps 1
// to 4 into <name> in the temporary folder rather than a new name, then 6 - how the tests hold the refusal of a
// folder that is already there.
//
// Its own messages are in English, as Install.cmd's and the installer's are: it runs before anything of the
// product is on the machine. The window speaks the product's languages, from the catalogs in the archive it
// carries.
//
// C# 5 only: this is compiled by the in-box csc (build/make_setup.py).
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.IO.Compression;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

// Each DLL this program's own code calls into is taken from System32 alone. Without this, .NET Framework looks
// for it in the program's folder first, by its full path, whatever SetDefaultDllDirectories says.
[assembly: DefaultDllImportSearchPaths(DllImportSearchPath.System32)]

namespace AntigravityAutoResumeSetup
{
    // Its own exit codes, apart from every one Install.cmd passes back (0, 1 and 14 today).
    internal static class Codes
    {
        internal const int Unguarded = 40;
        internal const int Configured = 41;
        internal const int Arguments = 42;
        internal const int Damaged = 43;
        internal const int NoFolder = 44;
        internal const int NotUnpacked = 45;
        internal const int NotStarted = 46;
        internal const int Cancelled = 47;
    }

    internal static class Program
    {
        // First of all, before anything loads a DLL: DLLs from System32 alone, or nothing runs. The rest is in a
        // method of its own, so compiling this one loads nothing more. A single-threaded apartment, for the window.
        [STAThread]
        static int Main(string[] arguments)
        {
            if (!Dlls.FromSystem32Only())
            {
                return Say.Stopped(Codes.Unguarded, Dlls.Unguarded, Waits(arguments));
            }
            string config = Dlls.ConfigBeside();
            if (config != null)
            {
                return Say.Stopped(Codes.Configured, string.Format(CultureInfo.InvariantCulture, Dlls.Configured,
                                                                   config), Waits(arguments));
            }
            return Started(arguments, Hook(arguments));
        }

        // Whether a stop is told to someone who waits for it - in a message box, where there is no console, or
        // with Enter, alone in a console of its own: not under a test's hook, and not with -Silent, which is what
        // a caller that has no one to tell passes (winget, a script). It is also whether there is a window.
        static bool Waits(string[] arguments)
        {
            return !Hook(arguments) && !Passed.Silent(arguments);
        }

        // A test's hook, which never waits for Enter: every one begins with two hyphens, and nothing Install.cmd
        // is given does. The one other word with two, HostApp.Outside, is a relaunched window's (Started).
        static bool Hook(string[] arguments)
        {
            return arguments.Length > 0 && arguments[0].StartsWith("--", StringComparison.Ordinal) &&
                   arguments[0] != AntigravityAutoResume.HostApp.Outside;
        }

        [MethodImpl(MethodImplOptions.NoInlining)]
        static int Started(string[] arguments, bool hook)
        {
            // A window this program relaunched outside another app's view (below) is told so by one more word, which
            // nothing else is given and Install.cmd never sees.
            bool relaunched = AntigravityAutoResume.HostApp.Relaunched(arguments);
            arguments = AntigravityAutoResume.HostApp.Without(arguments);
            bool wait = !hook && !Passed.Silent(arguments);
            bool modules = arguments.Length == 1 && arguments[0] == "--loaded-modules";
            string into = arguments.Length == 2 && arguments[0] == "--unpack-into" ? arguments[1] : null;
            if (hook ? !(modules || (into != null && Passed.Name(into))) : !Passed.Acceptable(arguments))
            {
                return Say.Stopped(Codes.Arguments, Passed.Refused, wait);
            }
            if (wait)
            {
                // v0.6.17: double-clicked inside another app's private view of Windows - started by an agent in the Codex
                // app or Claude - the installation would be registered where Windows never looks (HostApp). The window
                // opens outside instead, once, and this program ends; where it cannot, the window says so before it
                // installs (InstallerWindow.InsideNote). With -Silent there is no window to move, and install.ps1, which
                // Install.cmd runs, gets out by itself and passes its output and exit code back through here.
                string inside = AntigravityAutoResume.HostApp.Inside();
                if (inside != null && !relaunched &&
                    AntigravityAutoResume.HostApp.Relaunch(typeof(Program).Assembly.Location,
                                                     AntigravityAutoResume.HostApp.Arguments(arguments),
                                                     Environment.CurrentDirectory))
                {
                    return 0;
                }
                AntigravityAutoResume.HostApp.StuckInside = inside;
                return Windowed(arguments);
            }
            byte[] archive = Carried.Read();
            if (archive == null)
            {
                return Say.Stopped(Codes.Damaged, Damaged, wait);
            }
            // Before the folder is made, so a console window closed at any moment after it finds it removed.
            Closing.Watch();
            string reason;
            Folder folder = Folder.Fresh(into ?? "AntigravityAutoResume-Setup-" + Guid.NewGuid().ToString("N").Substring(0, 16),
                                         out reason);
            if (folder == null)
            {
                return Say.Stopped(Codes.NoFolder, reason, wait);
            }
            try
            {
                if (!hook)
                {
                    Say.Line("Antigravity Auto Resume setup: unpacking " + Embedded.Archive + " into " + folder.Path);
                }
                string failed = Unpacking.Into(archive, folder.Path);
                if (Closing.Now)
                {
                    // The console window was closed: there is no one to ask anything, and Install.cmd is not started
                    // in a console that is going away.
                    return Codes.NotStarted;
                }
                if (failed != null)
                {
                    return Say.Stopped(Codes.NotUnpacked, "This setup program stops here: " + failed, wait);
                }
                if (modules)
                {
                    Say.Raw(Json.Array(Loaded()) + "\n");
                }
                return hook ? 0 : Install(folder.Path, arguments, null);
            }
            finally
            {
                bool removed = folder.Remove();
                // A closed console window ends Install.cmd and what it started at the same moment as it tells this
                // program, so a file one of them held a moment ago is let go of soon: it is tried again while
                // Windows still gives this program time.
                while (!removed && Closing.Now && Closing.Left() > 400)
                {
                    Thread.Sleep(200);
                    removed = folder.Remove();
                }
                if (!removed && !Closing.Now)
                {
                    Say.Line("The temporary folder " + folder.Path + " could not be removed completely. It holds " +
                             "only an unpacked copy of " + Embedded.Archive + ", and can be deleted.");
                }
                Closing.Done();
            }
        }

        const string Damaged = "This setup program stops here: the archive it carries is not the one it was built " +
                               "with (its SHA-256 differs). The file is damaged - download it again.";

        // The window: the archive checked as above, then SetupWindow asks what Install.cmd would ask and runs
        // InstallFrom with the answers, which are Install.cmd's own switches and -Silent. Every line the window hears
        // goes into a fresh log as well, and the exit code last (SetupLog).
        static int Windowed(string[] arguments)
        {
            byte[] archive = Carried.Read();
            if (archive == null)
            {
                return Say.Stopped(Codes.Damaged, Damaged, Waits(arguments));
            }
            using (SetupLog log = SetupLog.Fresh())
            {
                int code = SetupWindow.Run(archive, arguments, delegate(IList<string> switches, Action<string> heard,
                                                                        Action<double> unpacked)
                {
                    return InstallFrom(archive, switches, log.Hearing(heard), unpacked);
                });
                log.Ended(code);
                return code;
            }
        }

        // What Started does with the archive, for the window: a fresh folder, the archive unpacked into it - its
        // share of the bar entry by entry - Install.cmd run there with `switches`, each line it prints `heard`, and
        // the folder removed - unless Install.cmd is still running from it past the window's limit (Install), and then it is
        // left to it. The window is not closed while Install.cmd runs (InstallerWindow.OnFormClosing).
        static int InstallFrom(byte[] archive, IList<string> switches, Action<string> heard, Action<double> unpacked)
        {
            string reason;
            Folder folder = Folder.Fresh("AntigravityAutoResume-Setup-" + Guid.NewGuid().ToString("N").Substring(0, 16),
                                         out reason);
            if (folder == null)
            {
                heard(reason);
                return Codes.NoFolder;
            }
            bool stillRunning = false;
            try
            {
                heard("Antigravity Auto Resume setup: unpacking " + Embedded.Archive + " into " + folder.Path);
                string failed = Unpacking.Into(archive, folder.Path, delegate(int done, int total)
                {
                    unpacked(total > 0 ? (double)done / total : 1.0);
                });
                if (failed != null)
                {
                    heard("This setup program stops here: " + failed);
                    return Codes.NotUnpacked;
                }
                int code = Install(folder.Path, switches, heard);
                stillRunning = code == AntigravityAutoResume.InstallerFlow.StillRunning;
                return code;
            }
            finally
            {
                // What Install.cmd started may hold a file a moment longer than Install.cmd itself.
                bool removed = stillRunning || folder.Remove();
                for (int tries = 0; !removed && tries < 10; tries++)
                {
                    Thread.Sleep(300);
                    removed = folder.Remove();
                }
                if (!removed)
                {
                    heard("The temporary folder " + folder.Path + " could not be removed completely. It holds only " +
                          "an unpacked copy of " + Embedded.Archive + ", and can be deleted.");
                }
            }
        }

        internal const string SignInAnswered = "ANTIGRAVITY_AUTO_RESUME_SETUP_SIGN_IN_ANSWERED";

        // Install.cmd as Explorer runs a double-clicked one - cmd.exe /c with the script's full path, in the
        // script's folder - from System32 by its full path, with /d so no AutoRun command of the machine's runs
        // first and moves it elsewhere. This is a Windows program, with no console to share, so cmd.exe gets a
        // console of its own that has no window (CREATE_NO_WINDOW) and nothing to read: what it and the installer
        // print comes back through pipes, and goes on to this program's own output byte for byte - or, for the
        // window, line by line to `heard`. Ctrl+C, where a console is there to press it in, is Install.cmd's to
        // answer, so this program outlives it and still removes the folder (Closing.OutliveCtrlC).
        static int Install(string folder, IList<string> arguments, Action<string> heard)
        {
            string script = Path.Combine(folder, "Install.cmd");
            if (!File.Exists(script))
            {
                const string none = "This setup program stops here: the archive it carries has no Install.cmd.";
                if (heard != null)
                {
                    heard(none);
                }
                return Say.Stopped(Codes.NotStarted, none, heard == null && !Passed.Silent(arguments));
            }
            ProcessStartInfo start = new ProcessStartInfo(Path.Combine(Environment.SystemDirectory, "cmd.exe"));
            start.Arguments = "/d /s /c \"\"" + script + "\"" +
                              (arguments.Count > 0 ? " " + string.Join(" ", arguments) : "") + "\"";
            start.WorkingDirectory = folder;
            start.UseShellExecute = false;
            start.CreateNoWindow = true;
            start.RedirectStandardInput = true;
            start.RedirectStandardOutput = true;
            start.RedirectStandardError = true;
            // The window reads how much of each step is done (InstallerProgress.Variable); a console run prints exactly
            // what it always did, whatever this program's own environment says.
            if (heard != null) start.EnvironmentVariables[AntigravityAutoResume.InstallerProgress.Variable] = "1";
            else start.EnvironmentVariables.Remove(AntigravityAutoResume.InstallerProgress.Variable);
            // And whether a person answered "Run at Windows sign-in" in it: a console run asks nobody (install.ps1).
            if (heard != null) start.EnvironmentVariables[SignInAnswered] = "1";
            else start.EnvironmentVariables.Remove(SignInAnswered);
            Closing.OutliveCtrlC();
            try
            {
                using (Process run = Process.Start(start))
                {
                    run.StandardInput.Close();
                    Thread output = Pass(run.StandardOutput.BaseStream, false, heard);
                    Thread errors = Pass(run.StandardError.BaseStream, true, heard);
                    Stopwatch waited = Stopwatch.StartNew();
                    while (!run.WaitForExit(200))
                    {
                        if (Closing.Now)
                        {
                            run.WaitForExit(Math.Max(0, Math.Min(1500, Closing.Left() - 2000)));
                            break;
                        }
                        // The window, which cannot be closed while this waits, says it is still working and leaves
                        // Install.cmd alone; a console has its own close button, and waits as it always did.
                        if (heard != null && waited.ElapsedMilliseconds >= AntigravityAutoResume.InstallerFlow.ScriptMilliseconds)
                        {
                            return AntigravityAutoResume.InstallerFlow.StillRunning;
                        }
                    }
                    if (run.HasExited)
                    {
                        output.Join(5000);
                        errors.Join(5000);
                    }
                    // Not exited only when the console was closed and Windows is about to end this program: the
                    // code reaches no one then.
                    return run.HasExited ? run.ExitCode : Codes.NotStarted;
                }
            }
            catch (Win32Exception error)
            {
                string said = "This setup program stops here: Install.cmd could not be started (" + error.Message + ").";
                if (heard != null)
                {
                    heard(said);
                }
                return Say.Stopped(Codes.NotStarted, said, heard == null && !Passed.Silent(arguments));
            }
        }

        // What Install.cmd prints, on a thread of its own: on to this program's output or error, byte for byte,
        // or to `heard` line by line, read as the UTF-8 it is written in (Install.cmd sets code page 65001, and
        // install.ps1 its output encoding).
        static Thread Pass(Stream from, bool error, Action<string> heard)
        {
            Thread pump = new Thread(delegate()
            {
                try
                {
                    if (heard == null)
                    {
                        using (Stream to = error ? Console.OpenStandardError() : Console.OpenStandardOutput())
                        {
                            from.CopyTo(to);
                        }
                        return;
                    }
                    using (StreamReader reader = new StreamReader(from, new UTF8Encoding(false)))
                    {
                        string line;
                        while ((line = reader.ReadLine()) != null)
                        {
                            heard(line);
                        }
                    }
                }
                catch (IOException)
                {
                    // Nobody reads this program's output any more: Install.cmd goes on all the same.
                }
            });
            pump.IsBackground = true;
            pump.Start();
            return pump;
        }

        static List<string> Loaded()
        {
            List<string> paths = new List<string>();
            using (Process self = Process.GetCurrentProcess())
            {
                foreach (ProcessModule module in self.Modules)
                {
                    paths.Add(module.FileName);
                }
            }
            return paths;
        }
    }

    // Taken from Codex Auto Resume's v0.6.27 line: what a windowed run heard, kept where it can be read once the window
    // has closed. Before, Repair, an uninstall or a reinstall from the window left no record anywhere: its lines lived
    // only on the window's pages. Each windowed run writes a fresh %TEMP%\AntigravityAutoResume-Setup.log - every line
    // the window hears but the progress counts (InstallerProgress.IsProgress), which move the window's bar and are kept
    // out of its log too, then the exit code, last. A -Silent run writes none: its bytes go to its caller, which keeps
    // them, and the temporary folder is left as it was found. A log that cannot be written is left unwritten, and the run
    // goes on all the same. Lines come from two threads at once (Pass), so they are written one at a time.
    internal sealed class SetupLog : IDisposable
    {
        internal const string Name = "AntigravityAutoResume-Setup.log";

        readonly object gate = new object();
        StreamWriter writer;

        SetupLog(StreamWriter writer)
        {
            this.writer = writer;
        }

        // Where a windowed run writes it: the user's temporary folder, as the folder it unpacks into.
        internal static string DefaultPath
        {
            get { return System.IO.Path.Combine(System.IO.Path.GetTempPath(), Name); }
        }

        public static SetupLog Fresh()
        {
            return Fresh(DefaultPath);
        }

        // Made new, whatever an earlier run left there, and readable while it is written; each line on its way at once,
        // so what a run that ended badly heard is there all the same.
        public static SetupLog Fresh(string path)
        {
            try
            {
                FileStream file = new FileStream(path, FileMode.Create, FileAccess.Write, FileShare.Read);
                StreamWriter opened = new StreamWriter(file, new UTF8Encoding(false));
                opened.NewLine = "\r\n";
                opened.AutoFlush = true;
                return new SetupLog(opened);
            }
            catch (IOException) { }
            catch (UnauthorizedAccessException) { }
            catch (NotSupportedException) { }
            catch (ArgumentException) { }
            return new SetupLog(null);
        }

        // `heard`, with each line written down first - but a progress count.
        public Action<string> Hearing(Action<string> heard)
        {
            return delegate(string line)
            {
                if (!AntigravityAutoResume.InstallerProgress.IsProgress(line))
                {
                    Write(line ?? "");
                }
                heard(line);
            };
        }

        // The run's exit code, last: nothing is written after it.
        public void Ended(int code)
        {
            Write("exit code: " + code.ToString(CultureInfo.InvariantCulture));
            Dispose();
        }

        void Write(string line)
        {
            lock (gate)
            {
                if (writer == null)
                {
                    return;
                }
                try
                {
                    writer.WriteLine(line);
                }
                catch (IOException)
                {
                    Close();
                }
            }
        }

        public void Dispose()
        {
            lock (gate)
            {
                Close();
            }
        }

        void Close()
        {
            StreamWriter closing = writer;
            writer = null;
            if (closing == null)
            {
                return;
            }
            try
            {
                closing.Dispose();
            }
            catch (IOException)
            {
                // What could not be written is lost; the run is not.
            }
        }
    }

    // Where this program takes DLLs from: Windows' System32 folder and nowhere else - the reporter's guard,
    // codex-compat-reporter gui/Program.cs, as it was released in 1.4.1.
    internal static class Dlls
    {
        const uint LOAD_LIBRARY_SEARCH_SYSTEM32 = 0x800;
        internal const string Unguarded =
            "This setup program stops here: Windows did not let it load DLLs from the System32 folder alone, and " +
            "then a DLL in the folder it is in, such as Downloads, could run in Windows' place. Windows 10 and 11 " +
            "let it.";
        internal const string Configured =
            "This setup program stops here: a file named {0} is beside it. .NET reads such a file as a program " +
            "like this one starts, and this one never comes with one, so it may have been put there to change " +
            "what runs. Delete that file, or move the setup program to a folder of its own.";

        [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool SetDefaultDllDirectories(uint directoryFlags);

        [DllImport("kernel32.dll", EntryPoint = "SetDllDirectoryW", CharSet = CharSet.Unicode, ExactSpelling = true,
                   SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool SetDllDirectory(string pathName);

        // SetDefaultDllDirectories, for every DLL loaded from here on and every DLL each of them loads; and
        // SetDllDirectory(""), which takes the current folder out of the older search that a load by a full path
        // with an altered search path still makes. When Windows has not the one, or refuses either, nothing runs.
        public static bool FromSystem32Only()
        {
            try
            {
                return SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) && SetDllDirectory("");
            }
            catch (EntryPointNotFoundException)
            {
                return false;
            }
        }

        // The name of a <program>.config beside it, or null. What .NET did with it before Main cannot be undone
        // here; what it would change later - which assemblies load, from where - does not happen, because the
        // program stops.
        public static string ConfigBeside()
        {
            string config = typeof(Dlls).Assembly.Location + ".config";
            return File.Exists(config) ? Path.GetFileName(config) : null;
        }
    }

    // What may be passed on to Install.cmd: its switches and plain values - letters, digits and hyphens, as
    // install.ps1 takes them. cmd.exe reads the line it is given, so a character it gives a meaning to
    // (& | < > ^ % " and the rest) would change what runs; such an argument is refused, not passed on.
    internal static class Passed
    {
        internal const string Refused =
            "This setup program stops here: it passes on to Install.cmd only switches and plain words - letters, " +
            "digits and hyphens, such as -SkipStartup - and was given something else.";

        // -Silent, as Install.cmd and Uninstall.cmd read it: nothing is asked and nothing waits for a key.
        public static bool Silent(IEnumerable<string> arguments)
        {
            foreach (string argument in arguments)
            {
                if (string.Equals(argument, "-Silent", StringComparison.OrdinalIgnoreCase))
                {
                    return true;
                }
            }
            return false;
        }

        public static bool Acceptable(string[] arguments)
        {
            foreach (string argument in arguments)
            {
                string word = argument.StartsWith("-", StringComparison.Ordinal) ? argument.Substring(1) : argument;
                if (!Name(word))
                {
                    return false;
                }
            }
            return true;
        }

        // Letters, digits and hyphens, beginning with a letter or a digit, at most 64 of them.
        public static bool Name(string word)
        {
            if (word.Length == 0 || word.Length > 64 || word[0] == '-')
            {
                return false;
            }
            foreach (char c in word)
            {
                if (!((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-'))
                {
                    return false;
                }
            }
            return true;
        }
    }

    // The archive this program carries: read whole, once, and held to the digest compiled in beside it; the
    // bytes that were checked are the bytes that are unpacked.
    internal static class Carried
    {
        public static byte[] Read()
        {
            using (Stream stream = typeof(Carried).Assembly.GetManifestResourceStream(Embedded.Resource))
            {
                if (stream == null || stream.Length != Embedded.Length)
                {
                    return null;
                }
                byte[] bytes = new byte[Embedded.Length];
                int at = 0;
                while (at < bytes.Length)
                {
                    int got = stream.Read(bytes, at, bytes.Length - at);
                    if (got <= 0)
                    {
                        return null;
                    }
                    at += got;
                }
                return string.Equals(Sha256(bytes), Embedded.Sha256, StringComparison.Ordinal) ? bytes : null;
            }
        }

        static string Sha256(byte[] bytes)
        {
            using (SHA256 sha = SHA256.Create())
            {
                StringBuilder hex = new StringBuilder(64);
                foreach (byte b in sha.ComputeHash(bytes))
                {
                    hex.Append(b.ToString("x2", CultureInfo.InvariantCulture));
                }
                return hex.ToString();
            }
        }
    }

    // A folder of this program's own in the user's temporary folder. CreateDirectory makes a new one or fails -
    // it never takes a folder or a junction that is already there - and the folder is then held open, without
    // FILE_SHARE_DELETE, so nothing can rename it or put a junction in its place while it is written and run.
    internal sealed class Folder
    {
        const int ERROR_ALREADY_EXISTS = 183;
        const uint FILE_READ_ATTRIBUTES = 0x80;
        const uint FILE_SHARE_READ = 0x1;
        const uint FILE_SHARE_WRITE = 0x2;
        const uint OPEN_EXISTING = 3;
        const uint FILE_FLAG_BACKUP_SEMANTICS = 0x02000000;
        const uint FILE_FLAG_OPEN_REPARSE_POINT = 0x00200000;
        const uint FILE_ATTRIBUTE_DIRECTORY = 0x10;
        const uint FILE_ATTRIBUTE_REPARSE_POINT = 0x400;

        [DllImport("kernel32.dll", EntryPoint = "CreateDirectoryW", CharSet = CharSet.Unicode, ExactSpelling = true,
                   SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool CreateDirectory(string path, IntPtr attributes);

        [DllImport("kernel32.dll", EntryPoint = "CreateFileW", CharSet = CharSet.Unicode, ExactSpelling = true,
                   SetLastError = true)]
        static extern SafeFileHandle CreateFile(string path, uint access, uint share, IntPtr attributes,
                                                uint disposition, uint flags, IntPtr template);

        [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool GetFileInformationByHandle(SafeFileHandle file, out Information information);

        // BY_HANDLE_FILE_INFORMATION: thirteen DWORDs, the attributes first.
        [StructLayout(LayoutKind.Sequential)]
        struct Information
        {
            public uint Attributes;
            public uint Created1, Created2, Accessed1, Accessed2, Written1, Written2;
            public uint Volume, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
        }

        public readonly string Path;
        SafeFileHandle held;

        Folder(string path, SafeFileHandle handle)
        {
            Path = path;
            held = handle;
        }

        public static Folder Fresh(string name, out string reason)
        {
            string path = System.IO.Path.Combine(System.IO.Path.GetTempPath(), name);
            reason = null;
            if (!CreateDirectory(LongName.Of(path), IntPtr.Zero))
            {
                int error = Marshal.GetLastWin32Error();
                reason = "This setup program stops here: " + path + (error == ERROR_ALREADY_EXISTS
                    ? " is already there, and it unpacks only into a folder it has just made."
                    : " could not be made (Windows error " + error.ToString(CultureInfo.InvariantCulture) + ").");
                return null;
            }
            SafeFileHandle handle = CreateFile(LongName.Of(path), FILE_READ_ATTRIBUTES,
                                               FILE_SHARE_READ | FILE_SHARE_WRITE, IntPtr.Zero, OPEN_EXISTING,
                                               FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, IntPtr.Zero);
            Information information;
            if (handle.IsInvalid || !GetFileInformationByHandle(handle, out information) ||
                (information.Attributes & FILE_ATTRIBUTE_DIRECTORY) == 0 ||
                (information.Attributes & FILE_ATTRIBUTE_REPARSE_POINT) != 0)
            {
                // Not the folder it made a moment ago. It is not this program's, so it is left as it is.
                handle.Dispose();
                reason = "This setup program stops here: the folder it made, " + path + ", was replaced by " +
                         "something else before it could be used.";
                return null;
            }
            return new Folder(path, handle);
        }

        // Lets go of the folder and removes it with everything in it, never following a link out of it: a
        // junction or a link inside is removed as the link it is. False when something could not be removed; true
        // once it is gone, so it can be asked again after a file in it was let go of. By its \\?\ name, as it
        // was written.
        public bool Remove()
        {
            held.Dispose();
            try
            {
                DirectoryInfo directory = new DirectoryInfo(LongName.Of(Path));
                if (!directory.Exists)
                {
                    return true;
                }
                Erase(directory);
                return true;
            }
            catch (IOException)
            {
                return false;
            }
            catch (UnauthorizedAccessException)
            {
                return false;
            }
        }

        static void Erase(DirectoryInfo directory)
        {
            foreach (FileSystemInfo item in directory.EnumerateFileSystemInfos())
            {
                DirectoryInfo inner = item as DirectoryInfo;
                if (inner != null && (item.Attributes & FileAttributes.ReparsePoint) == 0)
                {
                    Erase(inner);
                    continue;
                }
                if (inner != null)
                {
                    inner.Delete(false);
                    continue;
                }
                if ((item.Attributes & FileAttributes.ReadOnly) != 0)
                {
                    item.Attributes = FileAttributes.Normal;
                }
                item.Delete();
            }
            directory.Delete(false);
        }
    }

    // The archive, unpacked from the checked bytes into the new folder. Each entry is held to the folder first:
    // a name that climbs out of it, is rooted, names a drive, a stream or a device, or that Windows would store
    // under another name (a trailing dot or space) is refused, and so is a file that is already there. The
    // release's own archive has none of these; this is so that no archive could.
    internal static class Unpacking
    {
        // Telling `done`, where there is one, how many of the archive's entries are unpacked of how many, as it goes:
        // the window's bar (SetupWindow).
        public static string Into(byte[] archive, string folder, Action<int, int> done)
        {
            string root = Path.GetFullPath(folder).TrimEnd('\\') + "\\";
            int files = 0;
            try
            {
                using (ZipArchive zip = new ZipArchive(new MemoryStream(archive, false), ZipArchiveMode.Read))
                {
                    int entries = zip.Entries.Count, seen = 0;
                    foreach (ZipArchiveEntry entry in zip.Entries)
                    {
                        if (done != null)
                        {
                            done(seen++, entries);
                        }
                        string name = entry.FullName;
                        bool directory = name.EndsWith("/", StringComparison.Ordinal);
                        if (!Plain(directory ? name.Substring(0, name.Length - 1) : name))
                        {
                            return "the archive holds an entry named \"" + name + "\", which would not be unpacked " +
                                   "inside its folder.";
                        }
                        string target = Path.GetFullPath(root + name.Replace('/', '\\'));
                        if (!target.StartsWith(root, StringComparison.OrdinalIgnoreCase))
                        {
                            return "the archive holds an entry named \"" + name + "\", which would be unpacked " +
                                   "outside its folder.";
                        }
                        if (Closing.Now)
                        {
                            return "the console window was closed.";
                        }
                        // Written by the \\?\ name, which has no 260-character limit: the user's temporary folder
                        // can be long, and the release's own entries run to 62 characters below this folder.
                        string written = LongName.Of(target);
                        if (directory)
                        {
                            Directory.CreateDirectory(written);
                            continue;
                        }
                        Directory.CreateDirectory(Path.GetDirectoryName(written));
                        using (Stream source = entry.Open())
                        using (FileStream to = new FileStream(written, FileMode.CreateNew, FileAccess.Write,
                                                              FileShare.None))
                        {
                            source.CopyTo(to);
                        }
                        files++;
                    }
                }
            }
            catch (InvalidDataException error)
            {
                return "the archive could not be read (" + error.Message + ").";
            }
            catch (IOException error)
            {
                return "the archive could not be unpacked (" + error.Message + ").";
            }
            catch (UnauthorizedAccessException error)
            {
                return "the archive could not be unpacked (" + error.Message + ").";
            }
            if (done != null && files > 0)
            {
                done(1, 1);
            }
            return files > 0 ? null : "the archive it carries is empty.";
        }

        public static string Into(byte[] archive, string folder)
        {
            return Into(archive, folder, null);
        }

        static bool Plain(string name)
        {
            if (name.Length == 0 || name.Length > 400)
            {
                return false;
            }
            foreach (string part in name.Split('/'))
            {
                if (part.Length == 0 || part == "." || part == ".." || part.EndsWith(".", StringComparison.Ordinal) ||
                    part.EndsWith(" ", StringComparison.Ordinal))
                {
                    return false;
                }
                foreach (char c in part)
                {
                    if (c < ' ' || "\\:*?\"<>|".IndexOf(c) >= 0)
                    {
                        return false;
                    }
                }
            }
            return true;
        }
    }

    // A full path as the \\?\ name Windows reads without the 260-character limit that .NET Framework's file
    // functions and CreateDirectory keep for an ordinary one. The path it is given is already full and normalized
    // (GetTempPath, then GetFullPath), which is what such a name has to be: Windows takes it as it is.
    internal static class LongName
    {
        public static string Of(string path)
        {
            if (path.StartsWith(@"\\?\", StringComparison.Ordinal))
            {
                return path;
            }
            if (path.StartsWith(@"\\", StringComparison.Ordinal))
            {
                return @"\\?\UNC\" + path.Substring(2);
            }
            return @"\\?\" + path;
        }
    }

    // What closing the console window does. Windows tells every program in the console (CTRL_CLOSE_EVENT, and the
    // same at sign-out and shutdown) and ends each one when its handler returns, or after about five seconds.
    // Install.cmd and what it started end at once; this program's handler waits, up to Grace, for the folder to be
    // removed by the code that removes it anyway - Started's finally - which learns from Now that the window is
    // going and that it has Left() milliseconds.
    //
    // It is the one handler this program ever has: added once, before the folder is made, and never taken away.
    // Windows holds its list of handlers while one of them runs, and this one runs for as long as the folder is
    // being removed. Install used to add a handler for Ctrl+C (Console.CancelKeyPress) and take it away when
    // Install.cmd ended; when the window was closed as Install.cmd ended, taking it away waited for this handler,
    // which waited for the folder to be removed, until Windows ended the program with the folder still there.
    // So Ctrl+C and Ctrl+Break are this handler's too: left to Windows' own handler, which ends the program,
    // until Install.cmd is started, and answered here from then on (OutliveCtrlC).
    internal static class Closing
    {
        const uint CTRL_C_EVENT = 0;
        const uint CTRL_BREAK_EVENT = 1;
        const uint CTRL_CLOSE_EVENT = 2;
        const uint CTRL_LOGOFF_EVENT = 5;
        const uint CTRL_SHUTDOWN_EVENT = 6;
        const int Grace = 4500;

        delegate bool Handler(uint type);

        [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
        [return: MarshalAs(UnmanagedType.Bool)]
        static extern bool SetConsoleCtrlHandler(Handler handler, [MarshalAs(UnmanagedType.Bool)] bool add);

        // Held for as long as the process lives: Windows calls it through a pointer the collector cannot see.
        static readonly Handler heard = Heard;
        static readonly ManualResetEvent cleaned = new ManualResetEvent(false);
        static readonly Stopwatch clock = Stopwatch.StartNew();
        static long closedAt = -1;
        static volatile bool outliveCtrlC;

        public static void Watch()
        {
            SetConsoleCtrlHandler(heard, true);
        }

        // From Install.cmd's start to this program's end, Ctrl+C and Ctrl+Break are Install.cmd's to answer - it
        // is told on its own, in the same console - and they do not end this program, which still removes the
        // folder.
        public static void OutliveCtrlC()
        {
            outliveCtrlC = true;
        }

        public static bool Now
        {
            get { return Interlocked.Read(ref closedAt) >= 0; }
        }

        // Milliseconds left of the grace since the window was closed.
        public static int Left()
        {
            long at = Interlocked.Read(ref closedAt);
            return at < 0 ? Grace : (int)Math.Max(0, Grace - (clock.ElapsedMilliseconds - at));
        }

        public static void Done()
        {
            cleaned.Set();
        }

        static bool Heard(uint type)
        {
            if (type == CTRL_C_EVENT || type == CTRL_BREAK_EVENT)
            {
                // True is answered: Windows does not end the program. False goes on to Windows' own handler.
                return outliveCtrlC;
            }
            if (type != CTRL_CLOSE_EVENT && type != CTRL_LOGOFF_EVENT && type != CTRL_SHUTDOWN_EVENT)
            {
                return false;
            }
            Interlocked.CompareExchange(ref closedAt, clock.ElapsedMilliseconds, -1);
            cleaned.WaitOne(Left());
            // Then on to Windows' own handler, which ends the program as it always would have.
            return false;
        }
    }

    // What this program says, and whether someone has to read it before it ends. Double-clicked it has no console
    // (it is a Windows program), so a message it stops with is shown in a message box; alone in a console of its
    // own it would wait for Enter there; in a console someone else opened, for a test or with -Silent, neither.
    internal static class Say
    {
        [DllImport("kernel32.dll", ExactSpelling = true, SetLastError = true)]
        static extern uint GetConsoleProcessList([Out] uint[] processes, uint count);

        public static void Line(string text)
        {
            Console.Out.WriteLine(text);
        }

        public static void Raw(string text)
        {
            byte[] bytes = new UTF8Encoding(false).GetBytes(text);
            using (Stream output = Console.OpenStandardOutput())
            {
                output.Write(bytes, 0, bytes.Length);
            }
        }

        public static int Stopped(int code, string text, bool wait)
        {
            Console.Error.WriteLine(text);
            uint processes = GetConsoleProcessList(new uint[2], 2);
            if (wait && processes == 1)
            {
                Console.Error.WriteLine("Press Enter to close this window.");
                Console.In.ReadLine();
            }
            else if (wait && processes == 0)
            {
                // A Windows program with no console, double-clicked: a message box is where it is read.
                SetupWindow.Tell(text);
            }
            return code;
        }
    }

    internal static class Json
    {
        public static string Array(List<string> values)
        {
            StringBuilder text = new StringBuilder("[");
            for (int i = 0; i < values.Count; i++)
            {
                text.Append(i == 0 ? "\"" : ",\"");
                foreach (char c in values[i])
                {
                    if (c == '"' || c == '\\')
                    {
                        text.Append('\\').Append(c);
                    }
                    else if (c < ' ')
                    {
                        text.Append("\\u").Append(((int)c).ToString("x4", CultureInfo.InvariantCulture));
                    }
                    else
                    {
                        text.Append(c);
                    }
                }
                text.Append('"');
            }
            return text.Append(']').ToString();
        }
    }
}
