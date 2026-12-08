// Codex Auto Resume - the window's own caption: no title bar from Windows (v0.6.24, stage 1 surface A).
//
// The owner, 2026-11-13: no Windows title bar on any window or dialog of ours; the minimise, maximise and close buttons
// stand in the window's first card instead - the Dashboard's hero, the setup window's header card - and, on a dialog,
// a title row on its own ground (Soft.DialogBar; the owner's choice B, 2026-11-16) - drawn in the house's material, close red under the pointer (board TitleB,
// option B, 2026-11-15).
//
// Every window style Windows has today is kept - WS_CAPTION, WS_SYSMENU, WS_THICKFRAME for a sizable window, the boxes
// the form's properties ask for - and only the caption strip and the top frame are taken out of the client calculation
// (WM_NCCALCSIZE). Keeping the styles keeps what Windows does for a window that we do not do again: the Alt+Space window
// menu, Alt+F4, Win+arrow snap, Aero snap by dragging, the minimise and maximise animations, the taskbar button, and the
// desktop window manager's own border, shadow and rounding (plans/v0624-stage1-design.md, 3.1).
//
// Where the pointer is decides the rest (WM_NCHITTEST): the top resize band, the maximise button as HTMAXBUTTON - which is
// what gives Windows 11 its snap layouts on hover - the card and the empty ground as HTCAPTION, from which Windows' own
// move loop drags, snaps, double-click maximises and right-click opens the window menu, and everything else the client's.
// A control in the drag area lets the question through to the window (HTTRANSPARENT, DragThrough); a control a person
// acts on never does. Every button acts through WM_SYSCOMMAND, so what heard Windows' own caption buttons hears ours.
//
// The screen reader hears Windows' own words for the commands, read from the window menu; the buttons are never in the
// Tab order, as Windows' are not. Nothing here asks Windows anything per mouse move but where the pointer is: the
// rectangles a hit test reads are kept until the window's layout changes (ChromeHost.Layout).

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    /// What a window's hit test reads (Chrome.Hit), in its client coordinates: worked out once per layout, never per move.
    internal struct ChromeLayout
    {
        internal Size Client;
        /// A window that can be resized by its edges, and is: not maximised.
        internal bool Sizable, Maximized, Mirrored;
        /// v0.6.24 W5: the window's whole rectangle is its client area (its own outer corner, gui/SoftWindowShape.cs), so
        /// the left, right and bottom resize bands are answered here too, as the top one is.
        internal bool Edges;
        /// The top resize band, in device px: the frame Windows had at the top, now inside the client area.
        internal int Band;
        /// v0.6.24: how far along each edge from the window's corner its own cut-away corner reaches (WindowCorner.Span),
        /// in device px; 0 with Windows' corner.
        internal int CornerSpan;
        /// The three buttons, Empty where the window has none.
        internal Rectangle Minimize, Maximize, Close;
        internal bool MinimizeOn, MaximizeOn;
        /// What a person acts on inside the drag area (a button in the hero, the tabs, a card on the ground): the client's.
        internal Rectangle[] Solid;
        internal int SolidCount;
    }

    /// The pieces of the window's own caption that need no window: the hit test, the client calculation and the frame,
    /// pure, so the tests ask them a table (tests/test_gui_chrome_hit.py, test_gui_chrome_frame.py).
    internal static class Chrome
    {
        internal const int HTTRANSPARENT = -1, HTNOWHERE = 0, HTCLIENT = 1, HTCAPTION = 2, HTMINBUTTON = 8, HTMAXBUTTON = 9,
                           HTLEFT = 10, HTRIGHT = 11, HTTOP = 12, HTTOPLEFT = 13, HTTOPRIGHT = 14, HTBOTTOM = 15,
                           HTBOTTOMLEFT = 16, HTBOTTOMRIGHT = 17, HTCLOSE = 20;
        internal const int WM_NCCALCSIZE = 0x0083, WM_NCHITTEST = 0x0084, WM_NCMOUSEMOVE = 0x00A0, WM_NCLBUTTONDOWN = 0x00A1,
                           WM_NCLBUTTONUP = 0x00A2, WM_NCLBUTTONDBLCLK = 0x00A3, WM_NCMOUSELEAVE = 0x02A2, WM_SYSCOMMAND = 0x0112;
        internal const int SC_MINIMIZE = 0xF020, SC_MAXIMIZE = 0xF030, SC_RESTORE = 0xF120, SC_CLOSE = 0xF060;

        /// Windows' words where its window menu has none for a command (GetMenuString found nothing).
        internal const string MinimizeWord = "Minimize", MaximizeWord = "Maximize", RestoreWord = "Restore", CloseWord = "Close";

        [StructLayout(LayoutKind.Sequential)]
        internal struct RECT { public int Left, Top, Right, Bottom; }

        [DllImport("user32.dll")]
        private static extern bool AdjustWindowRectEx(ref RECT rect, int style, bool menu, int exStyle);

        /// What the pointer at `p` is over, as WM_NCHITTEST answers it - asked only where Windows' own answer was the client
        /// (DefWindowProc keeps the left, right and bottom frames). In order: the top resize band of a sizable window that
        /// is not maximised; the maximise button, HTMAXBUTTON while it does something (Windows 11's snap layouts open on
        /// it); minimise and close, which are the client's - they are controls of their own; maximised, the strip above
        /// each button to the window's top and the room past close to the screen's edge, as a maximised window's buttons
        /// are hit by flinging the pointer into the corner; what a person acts on; and the rest, the card and the ground, to
        /// drag by.
        internal static int Hit(Point p, ChromeLayout l)
        {
            if (p.X < 0 || p.Y < 0 || p.X >= l.Client.Width || p.Y >= l.Client.Height) return HTNOWHERE;
            // The length along each edge that resizes from the corner: twice the band, as Windows' own; with the window's own
            // corner, from the corner to a band past where its cut-away curve ends (CornerSpan) - re-check 5 found the
            // diagonal target only ~3 px at 150 %, the cut corner itself taking nothing (its clicks go to the window behind).
            int reach = Math.Max(2 * l.Band, l.Edges ? l.CornerSpan + l.Band : 0);
            if (l.Edges && l.Sizable && !l.Maximized)
            {
                // No frame round the window (its own outer corner): its bottom, left and right bands as its top one.
                int corner = reach;
                if (p.Y >= l.Client.Height - l.Band)
                {
                    if (p.X < corner) return HTBOTTOMLEFT;
                    if (p.X >= l.Client.Width - corner) return HTBOTTOMRIGHT;
                    return HTBOTTOM;
                }
                // Each side resizes from the corner it meets for `corner` along it - the top corners too (re-check 6: down
                // the sides they gave only HTLEFT and HTRIGHT, so a drag 30 px below the top-left corner went sideways).
                if (p.Y >= l.Band && p.X < l.Band)
                    return p.Y >= l.Client.Height - corner ? HTBOTTOMLEFT : p.Y < corner ? HTTOPLEFT : HTLEFT;
                if (p.Y >= l.Band && p.X >= l.Client.Width - l.Band)
                    return p.Y >= l.Client.Height - corner ? HTBOTTOMRIGHT : p.Y < corner ? HTTOPRIGHT : HTRIGHT;
            }
            if (l.Sizable && !l.Maximized && p.Y < l.Band)
            {
                int corner = reach;
                if (p.X < corner) return HTTOPLEFT;
                if (p.X >= l.Client.Width - corner) return HTTOPRIGHT;
                return HTTOP;
            }
            if (l.Maximize.Contains(p)) return l.MaximizeOn ? HTMAXBUTTON : HTCLIENT;
            if (l.Minimize.Contains(p) || l.Close.Contains(p)) return HTCLIENT;
            if (l.Maximized)
            {
                if (Above(p, l.Close)) return HTCLOSE;
                if (Above(p, l.Maximize)) return l.MaximizeOn ? HTMAXBUTTON : HTCLIENT;
                if (Above(p, l.Minimize)) return l.MinimizeOn ? HTMINBUTTON : HTCLIENT;
                if (!l.Close.IsEmpty && p.Y < l.Close.Bottom && (l.Mirrored ? p.X < l.Close.Left : p.X >= l.Close.Right))
                    return HTCLOSE;
            }
            for (int i = 0; i < l.SolidCount; i++)
                if (l.Solid[i].Contains(p)) return HTCLIENT;
            return HTCAPTION;
        }

        private static bool Above(Point p, Rectangle button)
        {
            return !button.IsEmpty && p.X >= button.Left && p.X < button.Right && p.Y < button.Top;
        }

        /// WM_NCCALCSIZE's answer: the client Windows worked out inside `proposed` (`computed`: inside the frames and the
        /// caption), with its top at the window's top - no caption and no top frame - and, maximised, as far below it as the
        /// frame Windows hangs past the screen's edge: the left frame it worked out is that thickness.
        internal static Rectangle ClientFor(Rectangle proposed, Rectangle computed, bool maximized)
        {
            int top = proposed.Top + (maximized ? Math.Max(0, computed.Left - proposed.Left) : 0);
            return Rectangle.FromLTRB(computed.Left, top, computed.Right, Math.Max(top, computed.Bottom));
        }

        /// The frame a window of `style` has round its client area once its caption is ours: the left, right and bottom
        /// frames Windows gives that style, and nothing at the top.
        internal static Padding Frame(int style, int exStyle)
        {
            Padding captioned = CaptionedFrame(style, exStyle);
            return new Padding(captioned.Left, 0, captioned.Right, captioned.Bottom);
        }

        /// The frame Windows gives a window of `style` with its own caption: what WinForms still counts where it works a
        /// window's size out with no way for us to answer (Uncaptioned).
        internal static Padding CaptionedFrame(int style, int exStyle)
        {
            var rect = new RECT();
            try
            {
                if (!AdjustWindowRectEx(ref rect, style, false, exStyle)) return Padding.Empty;
            }
            catch (Exception) { return Padding.Empty; }
            return new Padding(Math.Max(0, -rect.Left), Math.Max(0, -rect.Top), Math.Max(0, rect.Right), Math.Max(0, rect.Bottom));
        }

        /// A window size WinForms worked out from `client` with Windows' caption counted (`captioned`) - as the window is
        /// made (Form.FillInCreateParamsStartPosition) and as it comes back from maximised or minimised
        /// (Form.RestoreWindowBoundsIfNecessary), each through Control's own SizeFromClientSize(int, int), which no form can
        /// answer - is that client's window inside `frame`, with no caption. Any other size is kept as it was asked.
        internal static Size Uncaptioned(Size asked, Size client, Padding frame, Padding captioned)
        {
            if (client.IsEmpty || frame == captioned || asked != WindowSize(client, captioned)) return asked;
            return WindowSize(client, frame);
        }

        private const int WS_MAXIMIZE = 0x01000000, WS_MINIMIZE = 0x20000000;

        /// The window `created` makes, from the client `client`, with no caption: for a form's CreateParams, so a top-level
        /// window is made at the size its ClientSize says and not one Windows caption taller.
        internal static void Uncaption(CreateParams created, Size client)
        {
            Uncaption(created, client, false);
        }

        /// v0.6.24-beta.2: and, `frameless` (ChromeHost.Frameless: the window's outer corner is its own), with no frame at
        /// all - the window is that client, as its SizeFromClientSize says - or it is made a frame bigger than its ClientSize
        /// and the whole of it becomes its client (the setup window opened 906 x 903 for its 900 x 900 at 150 %).
        internal static void Uncaption(CreateParams created, Size client, bool frameless)
        {
            int style = created.Style & ~(WS_MAXIMIZE | WS_MINIMIZE);
            Size outer = Uncaptioned(new Size(created.Width, created.Height), client,
                                     frameless ? Padding.Empty : Frame(style, created.ExStyle), CaptionedFrame(style, created.ExStyle));
            created.Width = outer.Width;
            created.Height = outer.Height;
        }

        // ------------------------------------------------------------------ an auto-hide taskbar (or other appbar)

        [StructLayout(LayoutKind.Sequential)]
        private struct APPBARDATA
        {
            public int Size;
            public IntPtr Window;
            public int CallbackMessage;
            public int Edge;
            public RECT Rect;
            public IntPtr Param;
        }

        [DllImport("shell32.dll")]
        private static extern IntPtr SHAppBarMessage(int message, ref APPBARDATA data);

        private const int ABM_GETSTATE = 0x4, ABM_GETAUTOHIDEBAREX = 0xB, ABS_AUTOHIDE = 0x1;

        /// How much of the monitor a maximised window leaves at an edge where an auto-hide bar waits: the pointer reaches
        /// the bar there, and the bar can slide out over the window. Two pixels, as other windows with a caption of their
        /// own leave (one is lost to rounding at some scalings).
        internal const int AutoHideRoom = 2;

        /// The edges of `monitor` with an auto-hide appbar on them - the taskbar set to hide itself - each a bit, 1 << ABE_
        /// (left 1, top 2, right 4, bottom 8): asked of Windows (SHAppBarMessage) only while a window is maximised, and
        /// what the tests stub.
        internal static Func<Rectangle, int> AppBarEdges = AutoHideEdges;

        private static int AutoHideEdges(Rectangle monitor)
        {
            try
            {
                var state = new APPBARDATA();
                state.Size = Marshal.SizeOf(typeof(APPBARDATA));
                if ((SHAppBarMessage(ABM_GETSTATE, ref state).ToInt64() & ABS_AUTOHIDE) == 0) return 0;
                int edges = 0;
                for (int edge = 0; edge < 4; edge++)
                {
                    var bar = new APPBARDATA();
                    bar.Size = Marshal.SizeOf(typeof(APPBARDATA));
                    bar.Edge = edge;
                    bar.Rect = new RECT { Left = monitor.Left, Top = monitor.Top, Right = monitor.Right, Bottom = monitor.Bottom };
                    if (SHAppBarMessage(ABM_GETAUTOHIDEBAREX, ref bar) != IntPtr.Zero) edges |= 1 << edge;
                }
                return edges;
            }
            catch (Exception) { return 0; }
        }

        /// The client of a maximised window, `client`, short by AutoHideRoom at each edge of `monitor` in `edges`
        /// (AppBarEdges) that it reaches; where it stops short of that edge already (the work area), as it was.
        internal static Rectangle LeaveForAppBars(Rectangle client, Rectangle monitor, int edges)
        {
            int left = client.Left, top = client.Top, right = client.Right, bottom = client.Bottom;
            if ((edges & 1) != 0 && left <= monitor.Left) left = monitor.Left + AutoHideRoom;
            if ((edges & 2) != 0 && top <= monitor.Top) top = monitor.Top + AutoHideRoom;
            if ((edges & 4) != 0 && right >= monitor.Right) right = monitor.Right - AutoHideRoom;
            if ((edges & 8) != 0 && bottom >= monitor.Bottom) bottom = monitor.Bottom - AutoHideRoom;
            return Rectangle.FromLTRB(left, top, Math.Max(left, right), Math.Max(top, bottom));
        }

        /// Where a window whose visible box is `window` big goes over a window whose visible box is `owner`: centred on it,
        /// and held inside `work` (the work area of the monitor the owner is on) against the edge it would cross - its top
        /// left kept inside where it is larger than the work area. An empty `work` holds it nowhere.
        /// How far a pixel's colour is from its ground, in any channel, for it to be ink (a letter's or a glyph's): the
        /// faintest anti-aliased edge is ground, as the eye takes it.
        internal const int InkStep = 48;

        /// The first and last columns within `band` of `drawn` that hold ink against `ground` (X, Y); (-1, -1) for none.
        internal static Point InkColumns(Bitmap drawn, Color ground, Rectangle band)
        {
            band = Rectangle.Intersect(band, new Rectangle(0, 0, drawn.Width, drawn.Height));
            int first = -1, last = -1;
            for (int x = band.Left; x < band.Right; x++)
            {
                for (int y = band.Top; y < band.Bottom; y++)
                {
                    Color c = drawn.GetPixel(x, y);
                    if (Math.Abs(c.R - ground.R) > InkStep || Math.Abs(c.G - ground.G) > InkStep || Math.Abs(c.B - ground.B) > InkStep)
                    {
                        if (first < 0) first = x;
                        last = x;
                        break;
                    }
                }
            }
            return new Point(first, last);
        }

        /// v0.6.26 (audit G3): the first column of `drawn` from its left - or from its right, `fromEnd` - that holds ink
        /// against `ground`, read as InkColumns reads it, the picture read at once and the reading stopped at that column;
        /// -1 for none.
        internal static int FirstInkColumn(Bitmap drawn, Color ground, bool fromEnd)
        {
            int width = drawn.Width, height = drawn.Height;
            if (width <= 0 || height <= 0) return -1;
            BitmapData data = drawn.LockBits(new Rectangle(0, 0, width, height), ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            var pixels = new int[width * height];
            try
            {
                for (int y = 0; y < height; y++)
                    Marshal.Copy(new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), pixels, y * width, width);
            }
            finally { drawn.UnlockBits(data); }
            for (int i = 0; i < width; i++)
            {
                int x = fromEnd ? width - 1 - i : i;
                for (int y = 0; y < height; y++)
                {
                    int c = pixels[y * width + x];
                    if (Math.Abs(((c >> 16) & 0xFF) - ground.R) > InkStep || Math.Abs(((c >> 8) & 0xFF) - ground.G) > InkStep ||
                        Math.Abs((c & 0xFF) - ground.B) > InkStep)
                        return x;
                }
            }
            return -1;
        }

        internal static Point CentreOn(Rectangle owner, Size window, Rectangle work)
        {
            int x = owner.X + (owner.Width - window.Width) / 2, y = owner.Y + (owner.Height - window.Height) / 2;
            if (work.IsEmpty) return new Point(x, y);
            x = Math.Max(work.Left, Math.Min(x, work.Right - window.Width));
            y = Math.Max(work.Top, Math.Min(y, work.Bottom - window.Height));
            return new Point(x, y);
        }

        /// The window `client` needs inside `frame` (Frame): what Form.SizeFromClientSize answers once the caption is ours, so
        /// a form's ClientSize means what it says.
        internal static Size WindowSize(Size client, Padding frame)
        {
            return new Size(client.Width + frame.Horizontal, client.Height + frame.Vertical);
        }

        /// The client area of a window `outer` big inside `frame`.
        internal static Size ClientOf(Size outer, Padding frame)
        {
            return new Size(Math.Max(0, outer.Width - frame.Horizontal), Math.Max(0, outer.Height - frame.Vertical));
        }

        /// Whether a window has the minimise and maximise pair, as Windows draws it from its properties: with either box on,
        /// both - the one that is off drawn faint and doing nothing - and with both off, Close alone.
        internal static bool Pair(bool minimizeBox, bool maximizeBox)
        {
            return minimizeBox || maximizeBox;
        }

        private static readonly Regex KeyInBrackets = new Regex(@"\s*[\(（]&[^\)）][\)）]");

        /// A window menu item's words as a screen reader hears a caption button: its access key and its shortcut taken
        /// off - "Mi&nimize" is "Minimize", "&Close\tAlt+F4" is "Close", "최소화(&N)" is "최소화" - or `fallback`.
        internal static string CommandName(string menu, string fallback)
        {
            if (string.IsNullOrEmpty(menu)) return fallback;
            int tab = menu.IndexOf('\t');
            if (tab >= 0) menu = menu.Substring(0, tab);
            menu = KeyInBrackets.Replace(menu, "");
            menu = menu.Replace("&&", "\u0001").Replace("&", "").Replace("\u0001", "&").Trim();
            return menu.Length == 0 ? fallback : menu;
        }

        /// WCAG's relative luminance of `colour` (its alpha ignored).
        internal static double Luminance(Color colour)
        {
            Func<int, double> channel = delegate(int value)
            {
                double c = value / 255.0;
                return c <= 0.03928 ? c / 12.92 : Math.Pow((c + 0.055) / 1.055, 2.4);
            };
            return 0.2126 * channel(colour.R) + 0.7152 * channel(colour.G) + 0.0722 * channel(colour.B);
        }

        /// WCAG's contrast ratio of two colours, 1 to 21.
        internal static double Contrast(Color one, Color other)
        {
            double first = Luminance(one), second = Luminance(other);
            return (Math.Max(first, second) + 0.05) / (Math.Min(first, second) + 0.05);
        }

        /// A caption glyph's colour at rest over a day's scene (O6, the main session 2026-11-15): `muted` as on every other
        /// day where it stands out from what the scene puts under the glyph (`under`) by WCAG's 3:1 for what is not text;
        /// otherwise whichever of `ink` and `light` (OnAccent) stands out the more. Empty: keep `muted`.
        internal static Color OverScene(Color under, Color muted, Color ink, Color light)
        {
            if (Contrast(muted, under) >= 3.0) return Color.Empty;
            return Contrast(ink, under) >= Contrast(light, under) ? ink : light;
        }

        /// Whether this Windows has snap layouts on the maximise button (Windows 11, build 22000 on): where it does, the
        /// button shows them on hover and no tooltip of ours.
        internal static bool SnapLayouts
        {
            get { return Environment.OSVersion.Version.Major >= 10 && Environment.OSVersion.Version.Build >= 22000; }
        }
    }

    /// One window's caption: its three buttons in its first card, the controls it may be dragged by, and what it does with
    /// the messages Windows sends a window about its frame. The form's own WndProc hands each message here first
    /// (Intercept), with a way to hand it on to its base - no second window procedure.
    internal sealed class ChromeHost : IDisposable
    {
        internal delegate void Pass(ref Message m);

        [DllImport("user32.dll")]
        private static extern bool IsZoomed(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool PostMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);
        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll")]
        private static extern IntPtr GetSystemMenu(IntPtr window, bool revert);
        [DllImport("user32.dll", CharSet = CharSet.Unicode)]
        private static extern int GetMenuString(IntPtr menu, int item, StringBuilder text, int most, int flags);
        [DllImport("user32.dll")]
        private static extern bool TrackMouseEvent(ref TRACKMOUSEEVENT track);
        [DllImport("user32.dll")]
        private static extern int GetDpiForWindow(IntPtr window);
        [DllImport("user32.dll")]
        private static extern int GetSystemMetricsForDpi(int index, int dpi);
        [DllImport("user32.dll")]
        private static extern int GetSystemMetrics(int index);

        [StructLayout(LayoutKind.Sequential)]
        private struct TRACKMOUSEEVENT { public int Size; public int Flags; public IntPtr Window; public int HoverTime; }

        private const uint SWP_NOSIZE = 0x0001, SWP_NOMOVE = 0x0002, SWP_NOZORDER = 0x0004, SWP_NOACTIVATE = 0x0010,
                           SWP_FRAMECHANGED = 0x0020;
        private const int TME_LEAVE = 0x00000002, TME_NONCLIENT = 0x00000010;
        private const int SM_CYSIZEFRAME = 33, SM_CXPADDEDBORDER = 92;
        private const int MF_BYCOMMAND = 0;
        // How long the pointer rests on a button before its tooltip, as a tooltip of Windows' waits (ToolTip.InitialDelay).
        private const int TipDelay = 500;

        private readonly Form form;
        private readonly Control card, holder;
        internal readonly CaptionButton MinimizeButton, MaximizeButton, CloseButton;
        private readonly List<Control> drag = new List<Control>();
        private readonly List<DragThrough> hooks = new List<DragThrough>();
        private ChromeLayout layout;
        private bool dirty = true, tracking;
        private int ncHover, ncPressed;
        private SoftDayScene scene;
        private readonly Timer sceneBeat = new Timer();
        private readonly Timer tipWait = new Timer();
        private CaptionButton tipFor;
        private SoftTipWindow tip;
        private readonly LayoutEventHandler dirtied;
        // v0.6.24 W5: the window's own outer corner (gui/SoftWindowShape.cs), only where it asked for one and the switch is on.
        private WindowCorner corner;
        // v0.6.24-beta.2: the buttons stand in a row on the window's own ground (a dialog's title), not in a card's corner.
        private bool ground;

        private ChromeHost(Form form, Control card, Control holder)
        {
            this.form = form;
            this.card = card;
            this.holder = holder;
            MinimizeButton = new CaptionButton(this, Chrome.SC_MINIMIZE);
            MaximizeButton = new CaptionButton(this, Chrome.SC_MAXIMIZE);
            CloseButton = new CaptionButton(this, Chrome.SC_CLOSE);
            dirtied = delegate { dirty = true; };
            sceneBeat.Tick += delegate { SceneBeat(); };
            tipWait.Interval = TipDelay;
            tipWait.Tick += delegate { tipWait.Stop(); ShowTip(); };
        }

        /// The caption of `form`, its buttons standing in `card` at the card's top outer corner (Brand.CaptionInsetTop,
        /// CaptionInsetEnd), over everything in it. They are children of `holder` - the card itself, or a control the card is
        /// in, which lays out nothing it holds of its own accord (a Panel, a Form: never a table, never a SoftPage, which
        /// moves what it holds to its right when mirrored) - so they stand over what is laid on the card too (the day's scene).
        internal static ChromeHost Install(Form form, Control card, Control holder)
        {
            var host = new ChromeHost(form, card, holder);
            // Focus rings for the keyboard only, the mouse hiding them again (FocusCues; the owner, 2026-11-16).
            FocusCues.Watch(form);
            foreach (CaptionButton button in host.Buttons()) holder.Controls.Add(button);
            host.Raise();
            EventHandler place = delegate { host.Place(); };
            card.SizeChanged += place;
            card.LocationChanged += place;
            form.RightToLeftChanged += place;
            form.Resize += delegate { host.Maximized(); host.dirty = true; };
            form.Layout += delegate { host.dirty = true; };
            holder.Layout += delegate { host.dirty = true; };
            form.HandleCreated += delegate { host.Created(); };
            form.Disposed += delegate { host.Dispose(); };
            if (holder != form) host.Drag(holder);
            if (card != form) host.Drag(card);
            host.Place();
            if (form.IsHandleCreated) host.Created();
            return host;
        }

        /// v0.6.24 W5: the window's own outer corner - the card's, smoothed as the cards are - in place of Windows' round
        /// one, for the window that asks (the Dashboard, the setup window, and from the v0.6.24 final every dialog the
        /// Dashboard opens: SoftDialog.BuildTitle): only with Brand.WindowSquircle on, on Windows 11, outside High
        /// Contrast and a remote session (WindowShape.Wanted). Off, nothing is made and the window is as it was.
        internal void OwnCorner()
        {
            if (corner != null || !form.TopLevel || !WindowShape.Wanted()) return;
            corner = WindowCorner.Attach(form);
            corner.Changed += delegate { dirty = true; Grip(); };
            form.Layout += delegate { Grip(); };
            if (form.IsHandleCreated) Created();
            Grip();
        }

        // ------------------------------------------------------------------ the grip band, given by what lies in it

        // The controls that reach into the grip band (GripThrough), and the containers looked into for them.
        private readonly Dictionary<Control, GripThrough> grips = new Dictionary<Control, GripThrough>();
        private readonly HashSet<Control> watched = new HashSet<Control>();
        private bool gripping;

        /// v0.6.24 W5: with its own corner the window resizes from a band inside its edge (Chrome.Hit, ChromeLayout.Edges),
        /// but Windows asks the control under the pointer first, and a control that reaches into the band - the page
        /// under the tabs, the full width of the window (M-CORNER 2026-11-16, item 3: the left and right edges did not
        /// resize along the pages) - answered for it. Every control that reaches into the band, at any depth, gives the
        /// band to the window (HTTRANSPARENT there); the rest of it stays its own. Looked at again as anything that holds
        /// one is laid out, so a page built later, a control added and the mirrored window all give it too. Only controls
        /// that reach the band are looked into: nothing inside one that does not can reach it.
        private void Grip()
        {
            if (corner == null || gripping || form.IsDisposed) return;
            gripping = true;
            try { GripIn(form, Math.Max(1, TopBand())); }
            finally { gripping = false; }
        }

        private void GripIn(Control parent, int band)
        {
            Size client = form.ClientSize;
            foreach (Control child in parent.Controls)
            {
                if (child is CaptionButton || child.IsDisposed) continue;
                Rectangle at = InForm(child);
                bool reaches = at.Left < band || at.Top < band || at.Right > client.Width - band || at.Bottom > client.Height - band;
                if (!reaches) continue;
                if (!drag.Contains(child) && !grips.ContainsKey(child)) grips[child] = new GripThrough(child, this);
                if (watched.Add(child))
                {
                    child.Layout += delegate { Grip(); };
                    child.Disposed += delegate { Forget(child); };
                }
                if (child.Controls.Count > 0) GripIn(child, band);
            }
        }

        private void Forget(Control child)
        {
            GripThrough hook;
            if (grips.TryGetValue(child, out hook)) hook.Let();
            grips.Remove(child);
            watched.Remove(child);
        }

        /// Whether the pointer at `screen` is in the band the window is resized from (Chrome.Hit's edges), the window's own
        /// corner on.
        internal bool InGrip(Point screen)
        {
            if (corner == null || !form.IsHandleCreated || !form.TopLevel) return false;
            ChromeLayout l = Layout();
            if (!l.Edges || !l.Sizable || l.Maximized) return false;
            int hit = Chrome.Hit(form.PointToClient(screen), l);
            return hit >= Chrome.HTLEFT && hit <= Chrome.HTBOTTOMRIGHT;
        }

        /// The controls that give the grip band to the window now, for the tests.
        internal int Gripping
        {
            get { return grips.Count; }
        }

        /// The window's outer corner now: its own, or Windows' - round on Windows 11, square before.
        internal WindowShape.Corner OuterCorner
        {
            get
            {
                if (corner != null) return corner.Now;
                return WindowShape.Windows11 ? WindowShape.Corner.Round : WindowShape.Corner.Square;
            }
        }

        /// Whether the window has no frame at all (its own outer corner): its ClientSize is its size.
        internal bool Frameless
        {
            get { return corner != null && corner.Shaped; }
        }

        /// The window's own corner, for the tests; null where it has none.
        internal WindowCorner Corner
        {
            get { return corner; }
        }

        private IEnumerable<CaptionButton> Buttons()
        {
            yield return MinimizeButton;
            yield return MaximizeButton;
            yield return CloseButton;
        }

        /// The buttons in reading order: minimise, maximise, close from the left - mirrored, close, maximise, minimise, as a
        /// right-to-left Windows title bar has them.
        private CaptionButton[] Shown()
        {
            if (!Soft.OwnVisible(CloseButton)) return new CaptionButton[0];
            var shown = new List<CaptionButton>();
            if (Soft.OwnVisible(MinimizeButton)) shown.Add(MinimizeButton);
            if (Soft.OwnVisible(MaximizeButton)) shown.Add(MaximizeButton);
            shown.Add(CloseButton);
            if (Mirror.Of(form)) shown.Reverse();
            return shown.ToArray();
        }

        /// How wide the group of buttons is, for a card that keeps its words clear of it.
        internal int GroupWidth
        {
            get
            {
                int count = Shown().Length;
                return count == 0 ? 0 : count * Soft.Px(Brand.CaptionButtonW) + (count - 1) * Soft.Px(Brand.CaptionGap);
            }
        }

        /// Where the card is, in the coordinates of what holds the buttons.
        private Rectangle CardFace
        {
            get { return InHolder(card); }
        }

        /// Where `control` is in the coordinates of what holds the buttons: its client area when it is the holder.
        internal Rectangle InHolder(Control control)
        {
            if (control == holder) return holder.ClientRectangle;
            int x = 0, y = 0;
            for (Control c = control; c != null && c != holder; c = c.Parent)
            {
                x += c.Left;
                y += c.Top;
            }
            return new Rectangle(x, y, control.Width, control.Height);
        }

        /// The buttons as the form's properties say (Chrome.Pair) and where they go in the card.
        internal void Place()
        {
            bool pair = form.ControlBox && Chrome.Pair(form.MinimizeBox, form.MaximizeBox);
            MinimizeButton.Visible = pair;
            MaximizeButton.Visible = pair;
            // v0.6.24-beta.2 (the owner's rule, hide what cannot work; live re-check 7): a dialog's title row shows no
            // greyed button - its minimise only where it minimises, its maximise only where it really resizes (a sizable
            // border and MaximizeBox: the Timeline, the Log, the detection check, the compatibility report and Install
            // another version). The window's own title keeps Windows' pair.
            if (form is SoftDialog)
            {
                FormBorderStyle border = form.FormBorderStyle;
                bool sizes = border == FormBorderStyle.Sizable || border == FormBorderStyle.SizableToolWindow;
                MinimizeButton.Visible = form.ControlBox && form.MinimizeBox;
                MaximizeButton.Visible = form.ControlBox && form.MaximizeBox && sizes;
            }
            CloseButton.Visible = form.ControlBox;
            MinimizeButton.Enabled = form.MinimizeBox;
            MaximizeButton.Enabled = form.MaximizeBox;
            Rectangle face = CardFace;
            bool mirrored = Mirror.Of(form);
            int width = Soft.Px(Brand.CaptionButtonW), height = Soft.Px(Brand.CaptionButtonH), gap = Soft.Px(Brand.CaptionGap);
            int x = mirrored ? face.Left + Soft.Px(Brand.CaptionInsetEnd) : face.Right - Soft.Px(Brand.CaptionInsetEnd) - GroupWidth;
            // v0.6.24-beta.2 (the owner, 2026-11-16): a dialog's title row has its Close's cross as far in from the dialog's
            // end edge as the title's first letter is from its start (GlyphEnd, SoftDialog.TitleStart) - the right edge, the
            // left mirrored; the buttons' hit areas reach past it, the cross sets the look.
            if (ground && GlyphEnd >= 0 && Soft.OwnVisible(CloseButton))
            {
                // By ink (live re-check 7: the eye reads the glyph's own ink, not its box): the cross's first and last
                // inked columns as it is drawn at this size (CaptionButton.InkColumns).
                Point ink = CloseButton.InkColumns(new Size(width, height));
                // Mirrored, the left-to-right place mirrored (the cross's ink is symmetric in its button), from GlyphEnd as
                // the mirrored title gives it - the ink of its rightmost letter, where left to right it is its leftmost's -
                // so a mirrored dialog's buttons stand off their mirror by exactly that difference (MirrorCompare).
                int close = holder.ClientSize.Width - 1 - GlyphEnd - ink.Y;
                if (mirrored) close = holder.ClientSize.Width - width - close;
                x = mirrored ? close : close + width - GroupWidth;
            }
            // In a card, CaptionInsetTop below its top; in a row on the ground (OnGround), centred in the row.
            int y = ground ? face.Top + (face.Height - height) / 2 : face.Top + Soft.Px(Brand.CaptionInsetTop);
            foreach (CaptionButton button in Shown())
            {
                button.SetBounds(x, y, width, height);
                x += width + gap;
            }
            dirty = true;
        }

        /// The buttons over the card and over anything laid on it (the day's scene): just above what of the holder's the card
        /// is in, so the rest of the holder's order - its docking - is as it was.
        internal void Raise()
        {
            if (holder.IsDisposed || holder == card) return;
            Control under = card;
            while (under != null && under.Parent != holder) under = under.Parent;
            int top = under == null ? 0 : holder.Controls.GetChildIndex(under);
            foreach (CaptionButton button in Buttons())
                if (button.Parent == holder) holder.Controls.SetChildIndex(button, top);
        }

        /// The day's scene the buttons stand over (SoftDays): painted under each, and again as it moves.
        internal SoftDayScene Scene
        {
            get { return scene; }
            set
            {
                if (scene == value) return;
                scene = value;
                if (scene == null) return;
                scene.VisibleChanged += delegate { SceneBeat(); };
                scene.LocationChanged += delegate { InvalidateOverScene(); };
                scene.SizeChanged += delegate { InvalidateOverScene(); };
                Drag(scene);
                SceneBeat();
            }
        }

        // A frame of the scene under the buttons while it moves (SoftDayScene's own beat), a second's wait while it is held
        // still (battery saver, a locked session), and nothing once it is gone.
        private void SceneBeat()
        {
            bool shown = scene != null && !scene.IsDisposed && scene.Visible && scene.Look != null;
            if (!shown)
            {
                sceneBeat.Stop();
                return;
            }
            sceneBeat.Interval = scene.Moving && !scene.Stilled ? 33 : 1000;
            if (!sceneBeat.Enabled) sceneBeat.Start();
            if (scene.Moving && !scene.Stilled) InvalidateOverScene();
        }

        private void InvalidateOverScene()
        {
            if (scene == null) return;
            Rectangle under = InHolder(scene);
            foreach (CaptionButton button in Buttons())
                if (button.Visible && button.Bounds.IntersectsWith(under)) button.Invalidate();
        }

        /// The card's own colour, which a button shows at rest - in High Contrast the person's Window colour, a card's; on
        /// the ground (OnGround) the ground's own colour in both, the system colour the ground is drawn in there.
        internal Color Face
        {
            get
            {
                if (Palette.Contrast && !ground) return SystemColors.Window;
                return card.BackColor.A == 255 ? card.BackColor : Palette.Card;
            }
        }

        /// v0.6.24-beta.2 (the owner's choice B, 2026-11-16): `card` is no card but a row on the window's own ground - a
        /// dialog's title - and the buttons stand at its end, centred in its height, CaptionInsetEnd in from its edge.
        /// v0.6.24-beta.2: with OnGround, how far the Close cross's far end stands in from the holder's end edge (its right,
        /// its left mirrored), in device px; -1: the buttons CaptionInsetEnd in from the row's end, as a card has them.
        internal int GlyphEnd = -1;

        internal bool OnGround
        {
            get { return ground; }
            set
            {
                if (ground == value) return;
                ground = value;
                Place();
            }
        }

        /// `control` (and what Windows asks about the points over it) is one the window may be dragged by: the card, its words
        /// and light, the empty ground. Never a control a person acts on.
        internal void Drag(Control control)
        {
            if (control == null || control == form || drag.Contains(control)) return;
            drag.Add(control);
            hooks.Add(new DragThrough(control));
            control.Layout += dirtied;
            dirty = true;
        }

        internal bool Zoomed
        {
            get { return form.IsHandleCreated && form.TopLevel && IsZoomed(form.Handle); }
        }

        private void Maximized()
        {
            bool zoomed = Zoomed;
            if (zoomed == MaximizeButton.Restores) return;
            MaximizeButton.Restores = zoomed;
            Names();
        }

        // The window is made: its frame worked out again with no caption (SWP_FRAMECHANGED, before it is first shown), and
        // the buttons named as Windows names the commands.
        private void Created()
        {
            if (form.IsHandleCreated)
            {
                try
                {
                    SetWindowPos(form.Handle, IntPtr.Zero, 0, 0, 0, 0,
                                 SWP_NOSIZE | SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED);
                }
                catch (Exception) { }
            }
            Place();
            MaximizeButton.Restores = Zoomed;
            Names();
        }

        /// Each button's name for a screen reader and its tooltip: Windows' own word for the command, from the window menu
        /// (GetSystemMenu, GetMenuString), in Windows' language - or Chrome's fallback where the menu has none.
        internal void Names()
        {
            IntPtr menu = IntPtr.Zero;
            try { if (form.IsHandleCreated && form.TopLevel) menu = GetSystemMenu(form.Handle, false); }
            catch (Exception) { menu = IntPtr.Zero; }
            MinimizeButton.AccessibleName = Word(menu, Chrome.SC_MINIMIZE, Chrome.MinimizeWord);
            MaximizeButton.AccessibleName = MaximizeButton.Restores ? Word(menu, Chrome.SC_RESTORE, Chrome.RestoreWord)
                                                                    : Word(menu, Chrome.SC_MAXIMIZE, Chrome.MaximizeWord);
            CloseButton.AccessibleName = Word(menu, Chrome.SC_CLOSE, Chrome.CloseWord);
        }

        private static string Word(IntPtr menu, int command, string fallback)
        {
            if (menu == IntPtr.Zero) return fallback;
            try
            {
                var text = new StringBuilder(128);
                int length = GetMenuString(menu, command, text, text.Capacity, MF_BYCOMMAND);
                return Chrome.CommandName(length > 0 ? text.ToString() : null, fallback);
            }
            catch (Exception) { return fallback; }
        }

        // ------------------------------------------------------------------ what the pointer does

        /// The rectangles a hit test reads, worked out again only once the window's layout has changed since.
        internal ChromeLayout Layout()
        {
            if (!dirty) return layout;
            dirty = false;
            layout.Client = form.ClientSize;
            FormBorderStyle border = form.FormBorderStyle;
            layout.Sizable = border == FormBorderStyle.Sizable || border == FormBorderStyle.SizableToolWindow;
            layout.Maximized = Zoomed;
            layout.Mirrored = Mirror.Of(form);
            layout.Edges = Frameless;
            layout.CornerSpan = Frameless ? corner.Span : 0;
            layout.Band = layout.Sizable ? TopBand() : 0;
            layout.Minimize = Showing(MinimizeButton) ? InForm(MinimizeButton) : Rectangle.Empty;
            layout.Maximize = Showing(MaximizeButton) ? InForm(MaximizeButton) : Rectangle.Empty;
            layout.Close = Showing(CloseButton) ? InForm(CloseButton) : Rectangle.Empty;
            layout.MinimizeOn = MinimizeButton.Enabled;
            layout.MaximizeOn = MaximizeButton.Enabled;
            var solid = new List<Rectangle>();
            AddSolid(form, solid);
            foreach (Control container in drag) AddSolid(container, solid);
            layout.Solid = solid.ToArray();
            layout.SolidCount = layout.Solid.Length;
            return layout;
        }

        private static bool Showing(Control control)
        {
            return Soft.OwnVisible(control) && !control.IsDisposed;
        }

        private void AddSolid(Control container, List<Rectangle> solid)
        {
            foreach (Control child in container.Controls)
            {
                if (child is CaptionButton || drag.Contains(child) || !Soft.OwnVisible(child)) continue;
                solid.Add(InForm(child));
            }
        }

        private Rectangle InForm(Control control)
        {
            int x = 0, y = 0;
            for (Control c = control; c != null && c != form; c = c.Parent)
            {
                x += c.Left;
                y += c.Top;
            }
            return new Rectangle(x, y, control.Width, control.Height);
        }

        // The frame Windows had at the top - its sizing frame and padding at the window's DPI - kept as a band inside the
        // client area that resizes the window from its top edge.
        private int TopBand()
        {
            int dpi = 0;
            try { if (form.IsHandleCreated) dpi = GetDpiForWindow(form.Handle); }
            catch (Exception) { dpi = 0; }
            if (dpi <= 0) dpi = (int)Math.Round(96 * SettingsForm.DpiScale);
            try { return GetSystemMetricsForDpi(SM_CYSIZEFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi); }
            catch (Exception)
            {
                try { return (int)Math.Round((GetSystemMetrics(SM_CYSIZEFRAME) + GetSystemMetrics(SM_CXPADDEDBORDER)) * dpi / 96.0); }
                catch (Exception) { return Soft.Px(8); }
            }
        }

        /// v0.6.26 (audit G1): the wait cursor over the window, after what Windows itself does for the pointer there. Over a
        /// window a dialog of its own holds (HTERROR), Windows' handling first - a press there brings that dialog, or the
        /// setup window, forward, or sounds - then the wait cursor; over a resize band (HTLEFT to HTBOTTOMRIGHT) Windows'
        /// size arrows, the drag resizing as before; everywhere else the wait cursor alone.
        private static bool WaitCursor(ref Message m, Pass pass)
        {
            int hit = (short)(m.LParam.ToInt64() & 0xFFFF);
            if (hit >= Chrome.HTLEFT && hit <= Chrome.HTBOTTOMRIGHT)
            {
                pass(ref m);
                return true;
            }
            if (hit == HTERROR) pass(ref m);
            Cursor.Current = Cursors.WaitCursor;
            m.Result = (IntPtr)1;
            return true;
        }

        private const int HTERROR = -2;

        /// v0.6.26 (audit G4, from the editor's fix of the v0.6.24 final, live re-check 4): a wait that has ended gives the
        /// pointer its cursor at once wherever it rests, never moved - Windows asks for a cursor only as the pointer moves,
        /// so the hourglass stayed over a window that had answered. What is under it, where it is one of this thread's own
        /// windows (the window itself, also while its dialog holds it, a control, a dialog), is asked for its cursor as
        /// Windows asks it (WM_NCHITTEST, then WM_SETCURSOR as for a move); the arrow where none of ours is.
        internal static void PointerBack()
        {
            Cursor.Current = Cursors.Default;
            try
            {
                Point at = Cursor.Position;
                IntPtr under = PointerWindowAt(new PointerPoint { X = at.X, Y = at.Y });
                int process;
                if (under == IntPtr.Zero || PointerThreadOf(under, out process) != PointerThreadNow()) return;
                IntPtr where = (IntPtr)((at.Y & 0xFFFF) << 16 | (at.X & 0xFFFF));
                int hit = PointerAsk(under, Chrome.WM_NCHITTEST, IntPtr.Zero, where).ToInt32();
                PointerAsk(under, WM_SETCURSOR, under, (IntPtr)((0x0200 << 16) | (hit & 0xFFFF)));
            }
            catch (Exception) { /* no pointer to ask about (a locked session): the next move asks */ }
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct PointerPoint { public int X, Y; }

        [DllImport("user32.dll", EntryPoint = "WindowFromPoint")]
        private static extern IntPtr PointerWindowAt(PointerPoint point);
        [DllImport("user32.dll", EntryPoint = "GetWindowThreadProcessId")]
        private static extern int PointerThreadOf(IntPtr window, out int process);
        [DllImport("kernel32.dll", EntryPoint = "GetCurrentThreadId")]
        private static extern int PointerThreadNow();
        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr PointerAsk(IntPtr window, int message, IntPtr w, IntPtr l);

        /// Handles `m` before the form does: true when it is answered here and the form must not see it again.
        internal bool Intercept(ref Message m, Pass pass)
        {
            // v0.6.24: a window held off the screen until it has painted (WindowCorner.Cloak) comes on after its first paint.
            if (corner != null && m.Msg == WM_PAINT && corner.Cloaked)
            {
                try { pass(ref m); }
                finally { corner.Painted(); }
                return true;
            }
            // v0.6.24 final (live re-check 4, M3): a window that asks for the wait cursor (UseWaitCursor) has it over every
            // part of it. .NET gives it only over the client area a control answers HTCLIENT for: over the caption, the
            // ground that drags the window - and over the whole window while a dialog of its own holds it disabled, which
            // Windows asks as HTERROR - it gave the arrow, the moment a dialog that keeps its owner waiting was shown.
            if (m.Msg == WM_SETCURSOR && form.UseWaitCursor) return WaitCursor(ref m, pass);
            // v0.6.24 W5: the window's own corner first - its frame while it is cut, its region and companion as it moves.
            if (corner != null && corner.Intercept(ref m)) return true;
            if (corner != null && corner.Shaped && (m.Msg == WM_SETTEXT || m.Msg == WM_SETICON) && form.IsHandleCreated)
            {
                Unframed(ref m, pass);
                return true;
            }
            switch (m.Msg)
            {
                case Chrome.WM_NCCALCSIZE:
                    return CalcSize(ref m, pass);
                case WM_WINDOWPOSCHANGED:
                    return PositionChanged(ref m, pass);
                case Chrome.WM_NCHITTEST:
                    if (!form.TopLevel) return false;
                    pass(ref m);
                    if (m.Result.ToInt64() == Chrome.HTCLIENT)
                    {
                        long at = m.LParam.ToInt64();
                        var screen = new Point((short)(at & 0xFFFF), (short)((at >> 16) & 0xFFFF));
                        m.Result = (IntPtr)Chrome.Hit(form.PointToClient(screen), Layout());
                    }
                    return true;
                case Chrome.WM_NCMOUSEMOVE:
                {
                    int code = m.WParam.ToInt32();
                    NcHover(code);
                    // Windows 11 opens its snap layouts from the maximise button's hover: Windows' own handling of the move.
                    // Where there are none (Windows 10) the move goes no further, as over the other two.
                    if (code == Chrome.HTMAXBUTTON && Chrome.SnapLayouts) return false;
                    if (IsButton(code))
                    {
                        m.Result = IntPtr.Zero;
                        return true;
                    }
                    return false;
                }
                case Chrome.WM_NCMOUSELEAVE:
                    tracking = false;
                    NcHover(0);
                    NcPress(0);
                    return false;
                case Chrome.WM_NCLBUTTONDOWN:
                case Chrome.WM_NCLBUTTONDBLCLK:
                {
                    // Never handed on over a button: Windows would track and paint a button of its own there.
                    int code = m.WParam.ToInt32();
                    if (!IsButton(code)) return false;
                    NcPress(code);
                    m.Result = IntPtr.Zero;
                    return true;
                }
                case Chrome.WM_NCLBUTTONUP:
                {
                    int code = m.WParam.ToInt32();
                    if (!IsButton(code)) return false;
                    bool act = ncPressed == code;
                    NcPress(0);
                    if (act) Act(ButtonFor(code));
                    m.Result = IntPtr.Zero;
                    return true;
                }
            }
            return false;
        }

        private const int WM_SETTEXT = 0x000C, WM_SETICON = 0x0080, WM_PAINT = 0x000F, GWL_STYLE = -16, WS_CAPTION = 0x00C00000;
        private const int WM_SETCURSOR = 0x0020;

        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
        private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

        // v0.6.24 W5: a new title or icon, taken by Windows' own handling with the window's caption style off for that
        // moment. Windows paints the caption it keeps for those straight onto a window that has one, and while the
        // window's corner is its own that caption is the classic one (WindowCorner.Intercept); with no caption style it
        // paints nothing. Never WS_VISIBLE: the taskbar mark sets the window's icon several times a second, and with the
        // window marked hidden for each (2-37 ms, M-CORNER re-check 6) a click on it went through to the window behind.
        // The style bits alone, put back at once; nothing is moved, shown, hidden or framed again.
        private void Unframed(ref Message m, Pass pass)
        {
            IntPtr handle = form.Handle;
            long style = GetWindowLongPtr(handle, GWL_STYLE).ToInt64();
            long caption = style & WS_CAPTION;
            if (caption != 0) SetWindowLongPtr(handle, GWL_STYLE, new IntPtr(style & ~(long)WS_CAPTION));
            try { pass(ref m); }
            finally
            {
                if (caption != 0)
                {
                    long now = GetWindowLongPtr(handle, GWL_STYLE).ToInt64();
                    SetWindowLongPtr(handle, GWL_STYLE, new IntPtr(now | caption));
                }
            }
        }

        private static bool IsButton(int code)
        {
            return code == Chrome.HTMINBUTTON || code == Chrome.HTMAXBUTTON || code == Chrome.HTCLOSE;
        }

        private CaptionButton ButtonFor(int code)
        {
            return code == Chrome.HTMINBUTTON ? MinimizeButton : code == Chrome.HTMAXBUTTON ? MaximizeButton
                 : code == Chrome.HTCLOSE ? CloseButton : null;
        }

        // Windows' own calculation, then its top put back at the window's top (Chrome.ClientFor).
        private bool CalcSize(ref Message m, Pass pass)
        {
            if (m.LParam == IntPtr.Zero) return false;
            var proposed = (Chrome.RECT)Marshal.PtrToStructure(m.LParam, typeof(Chrome.RECT));
            pass(ref m);
            var computed = (Chrome.RECT)Marshal.PtrToStructure(m.LParam, typeof(Chrome.RECT));
            bool maximized = form.IsHandleCreated && form.TopLevel && IsZoomed(form.Handle);
            Rectangle client = Chrome.ClientFor(Rectangle.FromLTRB(proposed.Left, proposed.Top, proposed.Right, proposed.Bottom),
                                                Rectangle.FromLTRB(computed.Left, computed.Top, computed.Right, computed.Bottom),
                                                maximized);
            // Maximised over an auto-hide taskbar: a little of that edge left, or the bar could never be brought out.
            if (maximized)
            {
                try
                {
                    Rectangle monitor = Screen.FromRectangle(Rectangle.FromLTRB(proposed.Left, proposed.Top, proposed.Right, proposed.Bottom)).Bounds;
                    int edges = Chrome.AppBarEdges(monitor);
                    if (edges != 0) client = Chrome.LeaveForAppBars(client, monitor, edges);
                }
                catch (Exception) { /* the whole monitor, as before */ }
            }
            var answer = new Chrome.RECT { Left = client.Left, Top = client.Top, Right = client.Right, Bottom = client.Bottom };
            Marshal.StructureToPtr(answer, m.LParam, false);
            dirty = true;
            return true;
        }

        private const int WM_WINDOWPOSCHANGED = 0x0047;
        // The client the window had as it left its normal state, kept until it is back in it (Restoring).
        private Size restoreClient = Size.Empty;
        private bool restoring;

        // The window moved or changed state. WinForms keeps the client size a window had as it is maximised or minimised
        // (Form.UpdateWindowState) and gives it back on the way to normal (RestoreWindowBoundsIfNecessary) - as a window size
        // worked out with Windows' caption, which this window does not have. The same client is kept here, for Restoring.
        private bool PositionChanged(ref Message m, Pass pass)
        {
            if (!form.TopLevel) return false;
            FormWindowState before = form.WindowState;
            Size client = form.ClientSize;
            // v0.6.24 W5: kept through a message sent inside this one - the window's own corner cut again as it comes back
            // (SetWindowRgn), or the restored size itself - where WinForms gives the remembered size back a second time.
            bool outer = restoring;
            restoring = outer || before != FormWindowState.Normal;
            // Before WinForms handles the message - the one place it gives a kept size back (ForgetRestoredSize).
            ForgetRestoredSize();
            try { pass(ref m); }
            finally { restoring = outer; }
            FormWindowState after = form.WindowState;
            if (before == FormWindowState.Normal && after != FormWindowState.Normal)
            {
                restoreClient = client;
                ForgetRestoredSize();
            }
            else if (after == FormWindowState.Normal) restoreClient = Size.Empty;
            return true;
        }

        private static readonly System.Reflection.FieldInfo RestoredSpecified = typeof(Form).GetField("restoredWindowBoundsSpecified",
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.NonPublic);

        /// v0.6.24 W5: WinForms keeps the client size a window had as it leaves its normal state, and gives it back on the
        /// way to normal (Form.UpdateWindowState, RestoreWindowBoundsIfNecessary) - as a window size worked out with
        /// Windows' caption, which Restoring takes back off only where it can tell that is what it is. On the real 150 %
        /// monitor it could not (M-CORNER 2026-11-16: every restore grew the window by Windows' frame and caption at the
        /// system's scale; an unsnap, which WinForms remembers nothing for, did not). Forgotten as the window leaves its
        /// normal state was not enough: WinForms kept it again while the window was maximised (dev CI read All there, on a
        /// 1024 by 768 screen) and, from maximised, gave it back a moment after the restore (M-CORNER re-check: exact, then
        /// 0.1 to 0.35 s later 22 x 56 px bigger, again on every round). So it is forgotten before every
        /// WM_WINDOWPOSCHANGED WinForms handles - the one message it gives it back in - and the window comes back where
        /// Windows keeps it, its normal position, exactly as it left, as every other window does. A size set while the
        /// window is maximised is not given back either: Windows' normal position is the one restored.
        private void ForgetRestoredSize()
        {
            if (RestoredSpecified == null) return;
            try { RestoredSpecified.SetValue(form, BoundsSpecified.None); }
            catch (Exception) { /* Restoring answers what WinForms asks, as before */ }
        }

        /// The size the form's SetBoundsCore is asked for (`created` its CreateParams): on the way back from maximised or
        /// minimised, the window of the client it had then with no caption (Chrome.Uncaptioned) - exactly the size it had -
        /// where WinForms asks for that client's window with Windows' caption counted. Any other size, as asked. A window
        /// whose outer corner is its own again once it is back (Frameless: its corner is decided before this, in the same
        /// message) has no frame at all - its window is that client - or it would come back a frame bigger every time.
        internal void Restoring(ref int width, ref int height, BoundsSpecified specified, CreateParams created)
        {
            if (!restoring || restoreClient.IsEmpty || form.WindowState != FormWindowState.Normal) return;
            if ((specified & BoundsSpecified.Size) == 0) return;
            const int MaximizeOrMinimize = 0x01000000 | 0x20000000;
            int style = created.Style & ~MaximizeOrMinimize;
            Padding frame = Frameless ? Padding.Empty : Chrome.Frame(style, created.ExStyle);
            Size outer = Chrome.Uncaptioned(new Size(width, height), restoreClient, frame,
                                            Chrome.CaptionedFrame(style, created.ExStyle));
            width = outer.Width;
            height = outer.Height;
        }

        private void NcHover(int code)
        {
            if (code == ncHover) return;
            ncHover = code;
            CaptionButton over = IsButton(code) ? ButtonFor(code) : null;
            foreach (CaptionButton button in Buttons()) button.NcHover = button == over;
            if (over != null && !tracking && form.IsHandleCreated)
            {
                var track = new TRACKMOUSEEVENT();
                track.Size = Marshal.SizeOf(typeof(TRACKMOUSEEVENT));
                track.Flags = TME_LEAVE | TME_NONCLIENT;
                track.Window = form.Handle;
                try { tracking = TrackMouseEvent(ref track); }
                catch (Exception) { tracking = false; }
            }
        }

        private void NcPress(int code)
        {
            ncPressed = code;
            CaptionButton down = IsButton(code) ? ButtonFor(code) : null;
            foreach (CaptionButton button in Buttons()) button.NcPressed = button == down;
        }

        /// What a button does, through WM_SYSCOMMAND as Windows' own caption buttons do it - so the minimise animation, the
        /// window's FormClosing and a dialog's DialogResult are what they always were. Posted: a close the button's own click
        /// asks for comes after the click has finished.
        internal void Act(CaptionButton button)
        {
            if (button == null || !button.Enabled || !form.IsHandleCreated || !form.TopLevel) return;
            CloseTip();
            int command = button.Command == Chrome.SC_MAXIMIZE && Zoomed ? Chrome.SC_RESTORE : button.Command;
            PostMessage(form.Handle, Chrome.WM_SYSCOMMAND, (IntPtr)command, IntPtr.Zero);
        }

        // ------------------------------------------------------------------ tooltips (Windows shows one on its buttons)

        /// The pointer came onto `button` or left it: its tooltip after the time Windows waits, or none. The maximise
        /// button shows Windows 11's snap layouts instead.
        internal void Hovered(CaptionButton button, bool on)
        {
            if (on)
            {
                if (button == tipFor && (tip != null || tipWait.Enabled)) return;
                CloseTip();
                if (button == MaximizeButton && Chrome.SnapLayouts) return;
                tipFor = button;
                tipWait.Start();
                return;
            }
            if (button == tipFor) CloseTip();
        }

        private void ShowTip()
        {
            CaptionButton button = tipFor;
            if (button == null || button.IsDisposed || !button.Hot || !form.Visible) return;
            string text = button.AccessibleName ?? "";
            if (text.Length == 0) return;
            const TextFormatFlags flags = TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix | TextFormatFlags.Left | TextFormatFlags.Top;
            Size words = TextRenderer.MeasureText(text, Soft.BaseFont, new Size(int.MaxValue, int.MaxValue), flags);
            bool mirrored = Mirror.Of(form);
            tip = new SoftTipWindow(text, words, Soft.Px(8), Mirror.Words(mirrored, flags));
            Point at = Cursor.Position;
            tip.Show(mirrored ? at.X - tip.CardWidth : at.X, at.Y + Soft.Px(20), Screen.FromPoint(at).WorkingArea, Motion.Allowed(button));
        }

        internal void CloseTip()
        {
            tipWait.Stop();
            tipFor = null;
            if (tip != null) tip.Close(false);
            tip = null;
        }

        public void Dispose()
        {
            if (corner != null) corner.Dispose();
            corner = null;
            CloseTip();
            sceneBeat.Stop();
            sceneBeat.Dispose();
            tipWait.Dispose();
            foreach (DragThrough hook in hooks) hook.Let();
            hooks.Clear();
            foreach (GripThrough grip in grips.Values) grip.Let();
            grips.Clear();
        }
    }

    /// v0.6.24 (the owner, 2026-11-16: a page tab clicked with the mouse kept its blue keyboard ring): focus rings while a
    /// person moves by keyboard, never after the mouse - "focus-visible". Every control already draws its ring only as
    /// `Focused && ShowFocusCues`, which follows the top-level window's UISF_HIDEFOCUS; Windows and WinForms clear that
    /// bit on keyboard input (Tab, Alt, F10) and nothing ever set it again, so once cleared a click left a ring behind.
    ///
    /// One filter on the window thread's message loop, for every window of ours with this chrome (ChromeHost.Install) and
    /// every SoftDialog: a mouse press (left, right, middle or X, in the client area or on the frame) inside one of them -
    /// or in a popup it owns, a drop-down's list or a menu - sets UISF_HIDEFOCUS on that top-level window again
    /// (WM_CHANGEUISTATE UIS_SET, which Windows hands down to every control in it) before the press reaches the control,
    /// so the control it focuses and every other shows no ring. A key after which the focus stands on another control of
    /// the same window - Tab and Shift+Tab, an arrow along the page tabs or a group, an access key - clears it again
    /// (UIS_CLEAR), as WinForms does for Tab only: the arrows moved the focus with no ring. A key that moves no focus
    /// (typing, a drop-down's arrows) changes nothing. Where Windows' own setting shows keyboard cues always
    /// (SPI_GETKEYBOARDCUES) it ignores the set, and every ring stays: that person's choice. A picture (Soft.StillReady)
    /// is never given a ring here; the render mode hides them as it always did (WindowRender).
    internal static class FocusCues
    {
        [DllImport("user32.dll")]
        private static extern IntPtr GetAncestor(IntPtr window, int flags);
        [DllImport("user32.dll")]
        private static extern IntPtr GetWindow(IntPtr window, int command);
        [DllImport("user32.dll")]
        private static extern IntPtr GetFocus();
        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        private const int GA_ROOT = 2, GW_OWNER = 4;
        internal const int WM_CHANGEUISTATE = 0x0127, WM_QUERYUISTATE = 0x0129;
        internal const int UIS_SET = 1, UIS_CLEAR = 2, UISF_HIDEFOCUS = 0x1;
        private const int WM_KEYDOWN = 0x0100, WM_SYSKEYDOWN = 0x0104;

        // The windows watched, by the thread whose loop the filter is on: a window and its dialogs share one.
        [ThreadStatic] private static HashSet<Form> watched;
        [ThreadStatic] private static Filter filter;

        /// Watches `form` (idempotent) from the thread it is made on, for as long as it lives.
        internal static void Watch(Form form)
        {
            if (form == null) return;
            if (watched == null) watched = new HashSet<Form>();
            if (!watched.Add(form)) return;
            HashSet<Form> set = watched;
            form.Disposed += delegate { set.Remove(form); };
            // v0.6.24-beta.2 (live re-check 8): a window starts with its rings hidden - Windows gives a new window the cues
            // of the input that came last on the desktop, so a fresh Dashboard started from a script, or one reopened on
            // another monitor's scale (--reopened=1), showed a ring on its first tab with no key pressed. Hidden as its
            // window is made (again, when it is made anew) and as it is first shown; the first key that moves the focus
            // shows them, as ever.
            form.HandleCreated += delegate
            {
                Hide(form, true);
                // And once what made it has finished: WinForms gives a window made anew the cues its last one had.
                try { form.BeginInvoke((MethodInvoker)delegate { Hide(form, true); }); }
                catch (Exception) { }
            };
            form.Shown += delegate { Hide(form, true); };
            if (form.IsHandleCreated) Hide(form, true);
            if (filter == null)
            {
                filter = new Filter();
                Application.AddMessageFilter(filter);
            }
        }

        /// Whether a mouse message is a button going down: WM_LBUTTONDOWN, WM_RBUTTONDOWN, WM_MBUTTONDOWN, WM_XBUTTONDOWN,
        /// their double-clicks, and the same on the frame (WM_NCLBUTTONDOWN ... WM_NCXBUTTONDBLCLK), the caption included.
        internal static bool Press(int message)
        {
            switch (message)
            {
                case 0x0201: case 0x0203: case 0x0204: case 0x0206: case 0x0207: case 0x0209: case 0x020B: case 0x020D:
                case 0x00A1: case 0x00A3: case 0x00A4: case 0x00A6: case 0x00A7: case 0x00A9: case 0x00AB: case 0x00AD:
                    return true;
                default:
                    return false;
            }
        }

        /// The watched window `window` is in - its top-level window, or the nearest watched owner of a popup it is in.
        internal static Form Of(IntPtr window)
        {
            if (watched == null || watched.Count == 0 || window == IntPtr.Zero) return null;
            IntPtr root = GetAncestor(window, GA_ROOT);
            for (int depth = 0; root != IntPtr.Zero && depth < 8; depth++)
            {
                var form = Control.FromHandle(root) as Form;
                if (form != null && watched.Contains(form) && !form.IsDisposed) return form;
                IntPtr owner = GetWindow(root, GW_OWNER);
                root = owner == IntPtr.Zero ? IntPtr.Zero : GetAncestor(owner, GA_ROOT);
            }
            return null;
        }

        /// Sets (hidden) or clears the focus rings of `form` and every control in it.
        internal static void Hide(Form form, bool hidden)
        {
            if (form == null || form.IsDisposed || !form.IsHandleCreated || !form.TopLevel) return;
            int action = (hidden ? UIS_SET : UIS_CLEAR) | (UISF_HIDEFOCUS << 16);
            SendMessage(form.Handle, WM_CHANGEUISTATE, (IntPtr)action, IntPtr.Zero);
        }

        private sealed class Filter : IMessageFilter
        {
            public bool PreFilterMessage(ref Message m)
            {
                try
                {
                    int message = m.Msg;
                    if (Press(message))
                    {
                        Hide(Of(m.HWnd), true);
                    }
                    else if ((message == WM_KEYDOWN || message == WM_SYSKEYDOWN) && Soft.StillReady == null)
                    {
                        Form form = Of(m.HWnd);
                        if (form == null || !form.IsHandleCreated || !form.TopLevel || GetAncestor(m.HWnd, GA_ROOT) != form.Handle)
                            return false;
                        IntPtr before = GetFocus();
                        // Looked at once the key has been handled: the focus moves while it is (ProcessDialogKey).
                        form.BeginInvoke((MethodInvoker)delegate
                        {
                            try
                            {
                                if (form.IsDisposed || !form.IsHandleCreated) return;
                                IntPtr now = GetFocus();
                                if (now != before && now != IntPtr.Zero && GetAncestor(now, GA_ROOT) == form.Handle) Hide(form, false);
                            }
                            catch (Exception) { }
                        });
                    }
                }
                catch (Exception) { }
                return false;
            }
        }
    }

    /// A control that reaches into the window's grip band, giving that band to the window (ChromeHost.Grip): its answer
    /// to what the pointer is over is the window's there (HTTRANSPARENT), its own everywhere else.
    internal sealed class GripThrough : NativeWindow
    {
        private readonly Control control;
        private readonly ChromeHost host;
        private bool let;

        internal GripThrough(Control control, ChromeHost host)
        {
            this.control = control;
            this.host = host;
            control.HandleCreated += delegate { Take(); };
            control.HandleDestroyed += delegate { if (Handle != IntPtr.Zero) ReleaseHandle(); };
            Take();
        }

        private void Take()
        {
            if (let || !control.IsHandleCreated || Handle == control.Handle) return;
            if (Handle != IntPtr.Zero) ReleaseHandle();
            AssignHandle(control.Handle);
        }

        internal void Let()
        {
            let = true;
            if (Handle != IntPtr.Zero) ReleaseHandle();
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == Chrome.WM_NCHITTEST && !let)
            {
                long at = m.LParam.ToInt64();
                if (host.InGrip(new Point((short)(at & 0xFFFF), (short)((at >> 16) & 0xFFFF))))
                {
                    m.Result = (IntPtr)Chrome.HTTRANSPARENT;
                    return;
                }
            }
            base.WndProc(ref m);
        }
    }

    /// A control the window may be dragged by: it hands Windows' question of what the pointer is over on to the window
    /// beneath it (HTTRANSPARENT), which answers it (Chrome.Hit). A line cut short with an ellipsis keeps the question, and
    /// so its tooltip of the whole line.
    internal sealed class DragThrough : NativeWindow
    {
        private readonly Control control;
        private bool let;

        internal DragThrough(Control control)
        {
            this.control = control;
            control.HandleCreated += delegate { Take(); };
            control.HandleDestroyed += delegate { if (Handle != IntPtr.Zero) ReleaseHandle(); };
            Take();
        }

        private void Take()
        {
            if (let || !control.IsHandleCreated || Handle == control.Handle) return;
            if (Handle != IntPtr.Zero) ReleaseHandle();
            AssignHandle(control.Handle);
        }

        internal void Let()
        {
            let = true;
            if (Handle != IntPtr.Zero) ReleaseHandle();
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == Chrome.WM_NCHITTEST && !let && Through())
            {
                m.Result = (IntPtr)Chrome.HTTRANSPARENT;
                return;
            }
            base.WndProc(ref m);
        }

        private bool Through()
        {
            Form form = control.FindForm();
            if (form == null || !form.TopLevel) return false;
            var label = control as Label;
            if (label == null || !label.AutoEllipsis || string.IsNullOrEmpty(label.Text)) return true;
            Size words = TextRenderer.MeasureText(label.Text, label.Font, new Size(int.MaxValue, int.MaxValue),
                                                  TextFormatFlags.SingleLine | TextFormatFlags.NoPrefix);
            return words.Width <= label.ClientSize.Width - label.Padding.Horizontal;
        }
    }

    /// One of the window's caption buttons (minimise, maximise or close): its body only under the pointer - the soft well
    /// the tabs are pressed into, close filled red - gliding in the house's transition, its glyph drawn at the window's
    /// scale. Never in the Tab order and never given the keyboard, as Windows' are not; a screen reader finds it as a push
    /// button named with Windows' own word (ChromeHost.Names).
    internal sealed class CaptionButton : Control
    {
        private readonly ChromeHost host;
        internal readonly int Command;
        private readonly SoftSurfaceGlide glide;
        private bool hover, pressed, ncHover, ncPressed, restores;

        internal CaptionButton(ChromeHost host, int command)
        {
            this.host = host;
            Command = command;
            SetStyle(ControlStyles.UserPaint | ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.ResizeRedraw, true);
            SetStyle(ControlStyles.Selectable, false);
            TabStop = false;
            AccessibleRole = AccessibleRole.PushButton;
            AccessibleName = command == Chrome.SC_MINIMIZE ? Chrome.MinimizeWord
                           : command == Chrome.SC_MAXIMIZE ? Chrome.MaximizeWord : Chrome.CloseWord;
            glide = new SoftSurfaceGlide(this, Wanted);
        }

        /// The maximise button of a maximised window: its glyph two squares, its command Restore.
        internal bool Restores
        {
            get { return restores; }
            set
            {
                if (restores == value) return;
                restores = value;
                Invalidate();
            }
        }

        /// Under the pointer or held down, by the client's mouse or by the window's (the maximise button and, maximised,
        /// the strips over the buttons are the window's: ChromeHost.NcHover).
        internal bool Hot { get { return hover || ncHover; } }
        internal bool Down { get { return (pressed && hover) || ncPressed; } }

        internal bool NcHover
        {
            set
            {
                if (ncHover == value) return;
                ncHover = value;
                if (!value) ncPressed = false;
                Changed(false);
                host.Hovered(this, Hot);
            }
        }

        internal bool NcPressed
        {
            set
            {
                if (ncPressed == value) return;
                ncPressed = value;
                Changed(true);
            }
        }

        private void Changed(bool press)
        {
            glide.Changed(press ? Motion.Press : Motion.Duration);
            Invalidate();
        }

        /// What its state looks like: nothing but the glyph at rest, in `muted`; under the pointer a well and the glyph in
        /// ink - close filled with Danger and its glyph on it - and held down, the well's hairline (close: Danger 15 % of
        /// the way to ink). Faint and still where the window does not offer it. High Contrast: the person's Highlight.
        private SurfaceLook Wanted()
        {
            Color muted = Palette.Contrast ? SystemColors.WindowText : !overScene.IsEmpty ? overScene : Palette.Muted;
            Color none = SurfaceLook.None(Palette.Inset);
            // High Contrast: what is not offered is in the person's GrayText, as Windows draws a command that is off.
            if (!Enabled) return new SurfaceLook(none, none, Palette.Contrast ? SystemColors.GrayText : Soft.WithAlpha(muted, 0.43));
            if (!Hot && !Down) return new SurfaceLook(none, none, muted);
            if (Palette.Contrast) return new SurfaceLook(SystemColors.Highlight, SystemColors.Highlight, SystemColors.HighlightText);
            if (Command == Chrome.SC_CLOSE)
            {
                Color red = Down ? Soft.Mix(Palette.Danger, Palette.Ink, 0.15) : Palette.Danger;
                return new SurfaceLook(red, red, Palette.OnAccent);
            }
            return Down ? new SurfaceLook(Palette.Inset, Palette.Line, Palette.Ink)
                        : new SurfaceLook(Palette.Inset, Palette.Inset, Palette.Ink);
        }

        protected override void WndProc(ref Message m)
        {
            // The maximise button is the window's (HTMAXBUTTON, Chrome.Hit): Windows 11's snap layouts are asked of it there.
            if (m.Msg == Chrome.WM_NCHITTEST && Command == Chrome.SC_MAXIMIZE && Enabled)
            {
                Form form = FindForm();
                if (form != null && form.TopLevel)
                {
                    m.Result = (IntPtr)Chrome.HTTRANSPARENT;
                    return;
                }
            }
            base.WndProc(ref m);
        }

        protected override void OnMouseEnter(EventArgs e)
        {
            hover = true;
            Changed(false);
            host.Hovered(this, true);
            base.OnMouseEnter(e);
        }

        protected override void OnMouseLeave(EventArgs e)
        {
            hover = false;
            pressed = false;
            Changed(false);
            host.Hovered(this, Hot);
            base.OnMouseLeave(e);
        }

        protected override void OnMouseDown(MouseEventArgs e)
        {
            if (e.Button == MouseButtons.Left)
            {
                pressed = true;
                host.CloseTip();
                Changed(true);
            }
            base.OnMouseDown(e);
        }

        protected override void OnMouseUp(MouseEventArgs e)
        {
            bool act = pressed && e.Button == MouseButtons.Left && ClientRectangle.Contains(e.Location);
            pressed = false;
            Changed(true);
            base.OnMouseUp(e);
            if (act) host.Act(this);
        }

        protected override void OnEnabledChanged(EventArgs e)
        {
            base.OnEnabledChanged(e);
            glide.Changed();
            Invalidate();
        }

        // The glyph's colour at rest over the day's scene where the button stands (Chrome.OverScene), worked out each time the
        // scene under it is drawn; Empty on every other day, and wherever `muted` already stands out.
        private Color overScene = Color.Empty;

        /// What the glyph is drawn in at rest over the day's scene, or Empty (for the tests).
        internal Color OverSceneInk { get { return overScene; } }

        protected override void OnPaintBackground(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            SoftDayScene scene = host.Scene;
            Rectangle at = scene == null || scene.IsDisposed || !scene.Visible || scene.Look == null ? Rectangle.Empty : host.InHolder(scene);
            if (at.IsEmpty || !at.IntersectsWith(Bounds) || Width <= 0 || Height <= 0)
            {
                overScene = Color.Empty;
                g.FillRectangle(Soft.Fill(host.Face), ClientRectangle);
                return;
            }
            // The day's scene where it lies under the button, drawn by the scene itself - into a picture of the button, so
            // the glyph can be held to what is under it (O6) - then laid down.
            var under = Rectangle.Intersect(new Rectangle(Left - at.Left, Top - at.Top, Width, Height), scene.ClientRectangle);
            using (var drawn = new Bitmap(Width, Height, PixelFormat.Format32bppArgb))
            {
                using (Graphics b = Graphics.FromImage(drawn))
                {
                    b.FillRectangle(Soft.Fill(host.Face), new Rectangle(0, 0, Width, Height));
                    b.TranslateTransform(at.Left - Left, at.Top - Top);
                    b.SetClip(under, CombineMode.Intersect);
                    if (scene.Region != null) b.SetClip(scene.Region, CombineMode.Intersect);
                    using (var args = new PaintEventArgs(b, under)) InvokePaint(scene, args);
                }
                g.DrawImageUnscaled(drawn, 0, 0);
                overScene = Palette.Contrast ? Color.Empty
                          : Chrome.OverScene(UnderGlyph(drawn), Palette.Muted, Palette.Ink, Palette.OnAccent);
            }
        }

        // The mean colour of what lies in the glyph's box (Glyph) in a picture of the button.
        private Color UnderGlyph(Bitmap drawn)
        {
            int box = Math.Max(1, Soft.Px(Brand.CaptionGlyph));
            var glyph = Rectangle.Intersect(new Rectangle((Width - box) / 2, (Height - box) / 2, box, box), new Rectangle(0, 0, Width, Height));
            if (glyph.Width <= 0 || glyph.Height <= 0) return host.Face;
            BitmapData data = drawn.LockBits(glyph, ImageLockMode.ReadOnly, PixelFormat.Format32bppArgb);
            long r = 0, gr = 0, bl = 0;
            try
            {
                var row = new int[glyph.Width];
                for (int y = 0; y < glyph.Height; y++)
                {
                    Marshal.Copy(new IntPtr(data.Scan0.ToInt64() + (long)y * data.Stride), row, 0, glyph.Width);
                    foreach (int pixel in row)
                    {
                        r += (pixel >> 16) & 0xFF;
                        gr += (pixel >> 8) & 0xFF;
                        bl += pixel & 0xFF;
                    }
                }
            }
            finally { drawn.UnlockBits(data); }
            int count = glyph.Width * glyph.Height;
            return Color.FromArgb(255, (int)(r / count), (int)(gr / count), (int)(bl / count));
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            Graphics g = e.Graphics;
            SurfaceLook look = glide.Now;
            Rectangle face = ClientRectangle;
            float radius = Soft.PxF(Palette.RadiusSmall);
            if (look.Fill.A > 0 || look.Edge.A > 0)
            {
                // The well's inset shadow cannot fade: it comes in past half way, as a tab's does (NavButton).
                bool well = Command != Chrome.SC_CLOSE && Palette.Depth && !Palette.Contrast && Enabled && glide.Progress >= 0.5 &&
                            (Hot || Down);
                Soft.Body(g, face, radius, look.Fill, look.Edge, well);
            }
            Glyph(g, look.Ink);
        }

        /// The glyph in a box Brand.CaptionGlyph across, centred: minimise a line, maximise a square with small round
        /// corners, restore two of them, close a cross - each in a stroke of Brand.CaptionStroke, never under a device pixel,
        /// with round ends.
        /// Where the close cross's ink lies across a button `width` by `height` (Glyph): the ends of its strokes from 1 to 9 of
        /// its box, with their round caps - the extent the dialog's title row measures its end gap by (ChromeHost.GlyphEnd).
        internal static RectangleF CrossInk(int width, int height)
        {
            float unit = Soft.PxF(1.0), box = Soft.PxF(Brand.CaptionGlyph);
            float ox = (float)Math.Round((width - box) / 2f), oy = (float)Math.Round((height - box) / 2f);
            float half = Math.Max(1f, Soft.PxF(Brand.CaptionStroke)) / 2f;
            return RectangleF.FromLTRB(ox + unit - half, oy + unit - half, ox + 9 * unit + half, oy + 9 * unit + half);
        }

        /// The first and last columns the glyph inks as it is drawn at the button's size (X, Y), in the theme's ink on its
        /// canvas and read as ink past Chrome.InkStep: what the dialog's title row sets the cross's gap to its edge by
        /// (ChromeHost.GlyphEnd).
        internal Point InkColumns(Size size)
        {
            if (inkFor == size && inkColumns.Y >= 0) return inkColumns;
            int width = Math.Max(1, size.Width), height = Math.Max(1, size.Height);
            using (var drawn = new Bitmap(width, height, PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(drawn))
                {
                    g.Clear(Palette.Canvas);
                    glyphAt = new Size(width, height);
                    try { Glyph(g, Palette.Ink); }
                    finally { glyphAt = Size.Empty; }
                }
                inkColumns = Chrome.InkColumns(drawn, Palette.Canvas, new Rectangle(0, 0, width, height));
            }
            inkFor = size;
            return inkColumns;
        }

        private Size inkFor, glyphAt;
        private Point inkColumns = new Point(-1, -1);

        internal void Glyph(Graphics g, Color ink)
        {
            // At the button's size - or, read by InkColumns, at the size it is to have (glyphAt), the button untouched.
            int width = glyphAt.IsEmpty ? Width : glyphAt.Width, height = glyphAt.IsEmpty ? Height : glyphAt.Height;
            float unit = Soft.PxF(1.0), box = Soft.PxF(Brand.CaptionGlyph);
            float ox = (float)Math.Round((width - box) / 2f), oy = (float)Math.Round((height - box) / 2f);
            float stroke = Math.Max(1f, Soft.PxF(Brand.CaptionStroke));
            float corner = Soft.PxF(Brand.CaptionGlyphCorner);
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            using (var pen = new Pen(ink, stroke))
            {
                pen.StartCap = LineCap.Round;
                pen.EndCap = LineCap.Round;
                pen.LineJoin = LineJoin.Round;
                Func<double, float> x = delegate(double at) { return ox + (float)at * unit; };
                Func<double, float> y = delegate(double at) { return oy + (float)at * unit; };
                if (Command == Chrome.SC_MINIMIZE)
                    g.DrawLine(pen, x(0.5), y(5.5), x(9.5), y(5.5));
                else if (Command == Chrome.SC_CLOSE)
                {
                    g.DrawLine(pen, x(1), y(1), x(9), y(9));
                    g.DrawLine(pen, x(9), y(1), x(1), y(9));
                }
                else if (!restores)
                {
                    using (GraphicsPath square = Soft.Rounded(new RectangleF(x(0.65), y(0.65), 8.7f * unit, 8.7f * unit), corner))
                        g.DrawPath(pen, square);
                }
                else
                {
                    using (GraphicsPath front = Soft.Rounded(new RectangleF(x(0.65), y(2.35), 7f * unit, 7f * unit), corner))
                        g.DrawPath(pen, front);
                    // The square behind: what shows of it above and right of the front one.
                    using (var back = new GraphicsPath())
                    {
                        float left = x(2.35), top = y(0.65), right = x(9.35), bottom = y(7.65), d = 2 * corner;
                        back.AddLine(left, y(2.35), left, top + corner);
                        back.AddArc(left, top, d, d, 180, 90);
                        back.AddLine(left + corner, top, right - corner, top);
                        back.AddArc(right - d, top, d, d, 270, 90);
                        back.AddLine(right, top + corner, right, bottom - corner);
                        back.AddArc(right - d, bottom - d, d, d, 0, 90);
                        back.AddLine(right - corner, bottom, x(7.65), bottom);
                        g.DrawPath(pen, back);
                    }
                }
            }
            g.Restore(state);
        }

        protected override AccessibleObject CreateAccessibilityInstance()
        {
            return new CaptionAccessible(this);
        }

        internal void Press()
        {
            host.Act(this);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing) glide.Dispose();
            base.Dispose(disposing);
        }

        private sealed class CaptionAccessible : ControlAccessibleObject
        {
            private readonly CaptionButton owner;

            internal CaptionAccessible(CaptionButton owner) : base(owner) { this.owner = owner; }

            public override AccessibleRole Role { get { return AccessibleRole.PushButton; } }

            public override string DefaultAction { get { return "Press"; } }

            public override void DoDefaultAction() { owner.Press(); }

            public override AccessibleStates State
            {
                get
                {
                    AccessibleStates state = base.State;
                    if (!owner.Enabled) state |= AccessibleStates.Unavailable;
                    if (owner.Hot) state |= AccessibleStates.HotTracked;
                    if (owner.Down) state |= AccessibleStates.Pressed;
                    return state;
                }
            }
        }
    }

    /// A dialog of the window's (v0.6.24): a Form whose caption is ours. Its ClientSize means what it says - a Form works
    /// its window out from its styles, which still count WS_CAPTION - and Soft.DialogBar gives it its title row and the
    /// caption buttons in it (BuildTitle) as its window is made, once its own code has laid it out: a strip docked at its top, the
    /// last control it holds and so the first docked (Windows' docking goes from the last-added control inward). Since
    /// v0.6.24-beta.2 (the owner's choice B, 2026-11-16) the title is no card: its words and buttons stand on the dialog's own
    /// ground, in one row 8 px below its top and 8 px above its first card, 16 px in from its edges as its body card is - 42
    /// logical px where the title card took 62. The dialog grows once by the strip; everything it laid out stands below it as
    /// it stood, and its own controls keep their places in Controls.
    internal sealed class SoftDialog : Form
    {
        private ChromeHost chrome;
        private Panel titleGround;
        private TitleRowPanel titleRow;
        private Label titleWords;
        internal bool Titled;

        /// The title row, its words, the strip it stands in and the caption it holds (null until the dialog is made): for
        /// the tests and the audit.
        internal Panel TitleRow { get { return titleRow; } }
        internal Label TitleWords { get { return titleWords; } }
        internal Panel TitleGround { get { return titleGround; } }
        internal ChromeHost CaptionHost { get { return chrome; } }

        /// The title row's measures in logical px: the ground above and below it, and how far in from the side gap its words
        /// start (the mockup the owner chose).
        internal const int TitleAbove = 8, TitleWordsInset = 6;

        /// Every dialog of ours, titled or not, shows focus rings for the keyboard only (FocusCues; the owner, 2026-11-16).
        internal SoftDialog()
        {
            FocusCues.Watch(this);
        }

        /// How far the title's first letter stands in from the dialog's start edge (its left, its right mirrored), in device
        /// px: the side gap its card keeps (16), the words' inset in their row (TitleWordsInset), and the room Windows' text
        /// drawing keeps before a first letter (TitleLead). The Close cross stands as far in from the end edge.
        internal int TitleStart
        {
            get
            {
                Font font = titleWords == null ? Soft.RoleFont("heading") : titleWords.Font;
                // In the room the words have once laid out - a long title ends in an ellipsis there, and a mirrored one
                // drawn short of its room starts where that room says (test_gui_v0611_access, Persian at text size 2.25).
                Size room = titleWords == null || titleWords.Width <= 1 ? Size.Empty : titleWords.Size;
                return Soft.Px(16) + Soft.Px(TitleWordsInset) + TitleInkInset(Text, font, Mirror.Of(this), room);
            }
        }

        /// v0.6.24-beta.2 (live re-check 7: the title's first letter stood 41 px from the edge and the cross's last ink 34,
        /// at 150 %): how far in from the title words' start edge their first ink is - the text drawing's padding and the
        /// first letter's own bearing - as the title draws them (one line, from its left, or its right mirrored), black on
        /// white and read as Chrome.InkStep reads ink.
        internal static int TitleInkInset(string text, Font font, bool mirrored)
        {
            return TitleInkInset(text, font, mirrored, Size.Empty);
        }

        /// The same in `room` (the words' own size once laid out; Empty: as wide as they ask), with the ellipsis the words
        /// end in where the room is short of them.
        /// v0.6.26 (audit G3: 11-43 ms on every size change of a dialog, its whole width read pixel by pixel): read once per
        /// look - the words, their font, the direction, the theme's ink and ground, the row's height, and the room where it
        /// is short of them. Where they fit, the room's width does not move their first letter (one line from the start
        /// edge, Left or mirrored Right), so a dialog resized is never read again; and the reading stops at the first ink.
        internal static int TitleInkInset(string text, Font font, bool mirrored, Size room)
        {
            if (string.IsNullOrEmpty(text) || text.Trim().Length == 0) return TitleLead(font);
            TextFormatFlags flags = TextFormatFlags.SingleLine | TextFormatFlags.VerticalCenter | TextFormatFlags.NoPrefix |
                                    TextFormatFlags.EndEllipsis;
            flags |= mirrored ? TextFormatFlags.Right | TextFormatFlags.RightToLeft : TextFormatFlags.Left;
            Size size = TextRenderer.MeasureText(text, font, new Size(int.MaxValue, 0), flags);
            int width = Math.Min(4096, size.Width + 8), height = Math.Max(1, size.Height + 4);
            if (!room.IsEmpty)
            {
                // Short of the words: drawn in the room, with its ellipsis; else as wide as they ask, the same first letter.
                width = Math.Min(width, Math.Max(1, room.Width));
                height = Math.Max(1, room.Height);
            }
            string key = string.Join("|", new[] { text, font.Name, font.SizeInPoints.ToString(System.Globalization.CultureInfo.InvariantCulture),
                                                  ((int)font.Style).ToString(), mirrored ? "r" : "l", width.ToString(), height.ToString(),
                                                  Palette.Ink.ToArgb().ToString(), Palette.Canvas.ToArgb().ToString() });
            int found;
            if (titleInsets.TryGetValue(key, out found)) return found;
            TitleScans++;
            using (var drawn = new Bitmap(width, height, System.Drawing.Imaging.PixelFormat.Format32bppArgb))
            {
                using (Graphics g = Graphics.FromImage(drawn))
                {
                    g.Clear(Palette.Canvas);
                    TextRenderer.DrawText(g, text, font, new Rectangle(0, 0, width, height), Palette.Ink, Palette.Canvas, flags);
                }
                int ink = Chrome.FirstInkColumn(drawn, Palette.Canvas, mirrored);
                found = ink < 0 ? TitleLead(font) : mirrored ? width - 1 - ink : ink;
            }
            if (titleInsets.Count >= 256) titleInsets.Clear();
            titleInsets[key] = found;
            return found;
        }

        private static readonly Dictionary<string, int> titleInsets = new Dictionary<string, int>();

        /// How many times a title's first letter has been read from a drawing (TitleInkInset): for the tests.
        internal static int TitleScans;

        /// What a Label's text drawing keeps before its first letter in `font`: half of what its padding adds to the
        /// text's width (TextRenderer pads both sides alike).
        internal static int TitleLead(Font font)
        {
            int padded = TextRenderer.MeasureText("Ag", font, new Size(int.MaxValue, 0), TextFormatFlags.SingleLine).Width;
            int bare = TextRenderer.MeasureText("Ag", font, new Size(int.MaxValue, 0), TextFormatFlags.SingleLine | TextFormatFlags.NoPadding).Width;
            return Math.Max(0, (padded - bare) / 2);
        }

        /// How much of the dialog's height its title takes once it is made: 0 before.
        internal int TitleReserve { get { return titleGround == null ? 0 : titleGround.Height; } }

        /// The same of any dialog: what a dialog that fits its height to what it holds adds for its title.
        internal static int TitleRoom(Form dialog)
        {
            var soft = dialog as SoftDialog;
            return soft == null ? 0 : soft.TitleReserve;
        }

        // Made just before its window is - by ShowDialog, or by the first of its controls to need a window (the layout audit,
        // the render mode) - so its own code has laid it out, and the window is made with the title already in it.
        protected override void CreateHandle()
        {
            MakeTitle();
            // Decided as its window is made: it fades in (OpensWithFade) and is made layered, clear, to do so.
            fadeIn = TopLevel && Soft.StillReady == null && !Soft.ReduceMotion;
            base.CreateHandle();
        }

        /// Its title row now, if Soft.DialogBar asked for one and it has none yet: for what lays a dialog out without making
        /// its window (the layout audit's Materialise makes its controls' windows alone).
        internal void MakeTitle()
        {
            Gather();
            if (Titled && titleRow == null) BuildTitle();
        }

        // A control the dialog's code adds after the title (one that needed a window early): the strip stays the last, the
        // first docked; a row docked at its top or foot, or its body, joins the one card as the rest did (Gather).
        protected override void OnControlAdded(ControlEventArgs e)
        {
            base.OnControlAdded(e);
            if (gathered && e.Control != titleGround && e.Control.Dock != DockStyle.None) Gather();
            if (titleGround != null && e.Control != titleGround && titleGround.Parent == this)
                Controls.SetChildIndex(titleGround, Controls.Count - 1);
        }

        // ------------------------------------------------------------------------------------------------------------------
        // v0.6.24-beta.2, layout A (the owner, 2026-11-16, "한 카드에 모두"): under the title row, ONE card holds the dialog's
        // content and its buttons. A dialog's code lays its body on a card (the Dashboard's DialogBodyCard or DialogListCard: a
        // card alone on a ground docked to fill) and docks its button row - and any line it keeps above or below its body -
        // at its top or its foot on the dialog's ground, as it always did; as the window is made those rows move into that
        // card, in the order they stood: the lines above the body over it, the lines and the buttons below it under it, the
        // buttons at the card's foot, right-aligned as their row flows (mirrored in a mirrored dialog), ButtonsAbove over
        // them as the Dashboard's cards keep over theirs. Nothing is left below the card but the ground's own padding. The
        // dialog's height changes by what the rows take less or more in the card, so its body keeps the height it was laid
        // out at. A dialog whose body is on no such card is left as it is (the audit finds it: WindowAudit.AuditDialogCard).

        private bool gathered, gathering;
        private SoftCard bodyCard;
        private Control cardContent;
        private readonly List<Control> heads = new List<Control>(), foots = new List<Control>();

        /// The gap over the buttons in the card, and between the body and a line above or below it, in logical px.
        internal const int ButtonsAbove = 12, LineGap = 8;

        /// The one card holding the dialog's content and its buttons (null until the dialog is made, and where its body is on
        /// no card): for the tests and the audit.
        internal SoftCard BodyCard { get { return bodyCard; } }

        /// What the card held before the rows joined it - the body, or the list - in the row that takes the card's height.
        internal Control CardContent { get { return cardContent; } }

        /// What a row moved into the card takes of its height at `width`: its preferred height when it sizes itself, its own
        /// height otherwise, nothing while it is hidden (SoftStack.MeasuredRows counts the card's rows by it).
        internal static int RowHeight(Control row, int width)
        {
            if (!Soft.OwnVisible(row)) return 0;
            return row.AutoSize ? row.GetPreferredSize(new Size(Math.Max(1, width), 0)).Height : row.Height;
        }

        /// The rows docked at the dialog's top and foot moved into its body's card (see above); again for one added later.
        internal void Gather()
        {
            if (gathering) return;
            gathering = true;
            gathered = true;
            try { GatherRows(); }
            finally { gathering = false; }
        }

        private void GatherRows()
        {
            Control fill = null;
            var above = new List<Control>();
            var below = new List<Control>();
            // Windows docks from the last-added control inward: of the rows at the top the last added is the topmost, of the
            // rows at the foot the last added the lowest.
            for (int i = Controls.Count - 1; i >= 0; i--)
            {
                Control child = Controls[i];
                if (child == titleGround) continue;
                if (child.Dock == DockStyle.Top) above.Add(child);
                else if (child.Dock == DockStyle.Bottom) below.Insert(0, child);
                else if (child.Dock == DockStyle.Fill && fill == null) fill = child;
            }
            if (bodyCard == null && fill != null && fill.Controls.Count == 1)
            {
                var card = fill.Controls[0] as SoftCard;
                if (card != null && card.ColumnCount == 1 && card.Controls.Count == 1)
                {
                    bodyCard = card;
                    cardContent = card.Controls[0];
                }
            }
            if (bodyCard == null || (above.Count == 0 && below.Count == 0)) return;
            Control ground = bodyCard.Parent;
            int width = ClientSize.Width;
            int inner = Math.Max(1, width - ground.Padding.Horizontal - bodyCard.Padding.Horizontal);
            int was = 0, now = 0;
            foreach (Control row in above) was += RowHeight(row, width);
            foreach (Control row in below) was += RowHeight(row, width);
            // Where the keyboard starts, as the dialog's code chose it: taking a row out of the dialog takes the choice with it.
            Control active = ActiveControl;
            SuspendLayout();
            bodyCard.SuspendLayout();
            try
            {
                // Rows of the card's own table, each as tall as it asks, the body's row taking what is left: the body stays
                // in the card's cell, measured as it always was (two tables deep, SoftStack.Measured).
                foreach (Control row in above)
                {
                    Controls.Remove(row);
                    Seat(row, false);
                    heads.Add(row);
                }
                foreach (Control row in below)
                {
                    Controls.Remove(row);
                    Seat(row, true);
                    foots.Add(row);
                }
                bodyCard.RowStyles.Clear();
                bodyCard.RowCount = heads.Count + 1 + foots.Count;
                int at = 0;
                foreach (Control row in heads) Place(row, at++, new RowStyle(SizeType.AutoSize));
                Place(cardContent, at++, new RowStyle(SizeType.Percent, 100f));
                foreach (Control row in foots) Place(row, at++, new RowStyle(SizeType.AutoSize));
                var stack = ground as SoftStack;
                if (stack != null)
                {
                    stack.MeasuredRows.Clear();
                    stack.MeasuredRows.AddRange(heads);
                    stack.MeasuredRows.AddRange(foots);
                }
                foreach (Control row in above) now += RowHeight(row, inner);
                foreach (Control row in below) now += RowHeight(row, inner);
            }
            finally { bodyCard.ResumeLayout(false); }
            ClientSize = new Size(width, Math.Max(1, ClientSize.Height - was + now));
            ResumeLayout(true);
            if (active != null && !active.IsDisposed && active != ActiveControl && Contains(active)) ActiveControl = active;
        }

        private void Place(Control row, int at, RowStyle style)
        {
            bodyCard.RowStyles.Add(style);
            if (row.Parent == bodyCard) bodyCard.SetCellPosition(row, new TableLayoutPanelCellPosition(0, at));
            else bodyCard.Controls.Add(row, 0, at);
        }

        // A row as it stands in the card: across the card's width inside its padding, no inset of its own at the sides, the
        // gap to the body on the side it faces, on the card's colour.
        private void Seat(Control row, bool foot)
        {
            row.Dock = DockStyle.Fill;
            row.Margin = new Padding(0);
            int gap = Soft.Px(foot && Holds<ButtonBase>(row) ? ButtonsAbove : LineGap);
            row.Padding = foot ? new Padding(0, gap, 0, 0) : new Padding(0, 0, 0, gap);
            Recolour(row);
        }

        private static bool Holds<T>(Control row) where T : Control
        {
            foreach (Control child in row.Controls)
                if (child is T) return true;
            return false;
        }

        // What stood on the dialog's ground in its colour takes the card's; a text box and a button keep their own.
        private void Recolour(Control control)
        {
            if (control is SoftTextArea || control is ButtonBase) return;
            if (control.BackColor.ToArgb() == BackColor.ToArgb() || control.BackColor.ToArgb() == Palette.Canvas.ToArgb())
                control.BackColor = bodyCard.BackColor;
            foreach (Control child in control.Controls) Recolour(child);
        }

        /// Esc closes a dialog with nothing to answer, which has no Cancel button for it to press (the owner, 2026-11-16:
        /// no bottom Close on such a dialog - the title row's X closes it, and Esc still does).
        protected override bool ProcessDialogKey(Keys keyData)
        {
            if (keyData == Keys.Escape && CancelButton == null)
            {
                Close();
                return true;
            }
            return base.ProcessDialogKey(keyData);
        }

        // ------------------------------------------------------------------------------------------------------------------
        // v0.6.24-beta.2 (the owner, 2026-11-16): while the dialog is open its owner is dimmed (DialogVeil) - shown as the
        // dialog is, gone as it closes.
        private DialogVeil veil;

        /// The veil over the owner while the dialog shows (null otherwise): for the tests.
        internal DialogVeil Veil { get { return veil; } }

        private void Unveil()
        {
            DialogVeil was = veil;
            veil = null;
            if (was != null) was.Dispose();
        }

        protected override void OnFormClosed(FormClosedEventArgs e)
        {
            StopFade();
            Unveil();
            base.OnFormClosed(e);
        }

        private void BuildTitle()
        {
            int gap = Soft.Px(16), above = Soft.Px(TitleAbove);
            titleGround = new Panel();
            titleGround.BackColor = BackColor;
            titleGround.Margin = new Padding(0);
            // The row and its words take the ground's colour from what they stand in: no card of their own.
            titleRow = new TitleRowPanel();
            titleRow.Margin = new Padding(0);
            titleWords = new Label();
            titleWords.AutoSize = false;
            titleWords.Dock = DockStyle.Fill;
            titleWords.Margin = new Padding(0);
            // One step under a card's title (RoleFont "title", 1.5 pt larger): the window's font at 600, a heading's.
            titleWords.Font = Soft.RoleFont("heading");
            titleWords.ForeColor = Palette.Ink;
            titleWords.TextAlign = ContentAlignment.MiddleLeft;
            titleWords.AutoEllipsis = true;
            titleWords.UseMnemonic = false;
            titleWords.Text = Text;
            // The cross follows the words' room as the dialog is laid out and resized (TitleStart).
            titleWords.SizeChanged += delegate
            {
                if (chrome == null) return;
                int start = TitleStart;
                if (start == chrome.GlyphEnd) return;
                chrome.GlyphEnd = start;
                chrome.Place();
            };
            TextChanged += delegate
            {
                if (titleWords == null) return;
                titleWords.Text = Text;
                // The cross's gap follows the title's first letter (TitleStart).
                if (chrome != null)
                {
                    chrome.GlyphEnd = TitleStart;
                    chrome.Place();
                }
            };
            titleRow.Controls.Add(titleWords);
            int line = Math.Max(titleWords.Font.Height,
                                TextRenderer.MeasureText("Ag", titleWords.Font, new Size(int.MaxValue, 0), TextFormatFlags.NoPrefix).Height);
            int height = Math.Max(line, Soft.Px(Brand.CaptionButtonH));
            titleGround.Height = above + height + above;
            titleGround.Width = ClientSize.Width;
            titleRow.SetBounds(gap, above, Math.Max(1, ClientSize.Width - 2 * gap), height);
            titleRow.Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right;
            titleGround.Controls.Add(titleRow);
            chrome = ChromeHost.Install(this, titleRow, titleGround);
            // v0.6.24 final (the owner, 2026-11-20, "대시보드 앱 안에서 뜨는 창들은 스쿼글이 아니네"): the Dashboard's own outer
            // corner, through its one call and with its exceptions (WindowShape.Wanted, WindowShape.Decide) - the card's
            // corner at the design's card radius (Palette.RadiusCard: a dialog is its title row and one card on its ground,
            // as the Dashboard is its cards on its ground, so its outer corner is the Dashboard's). Asked before the dialog
            // grows by its strip below, so its ClientSize is then its window. Only a top-level dialog: one laid out as a
            // child (the layout audit, the render mode) has none. The dialog keeps its own cloak and fade (HostCloaks).
            chrome.OwnCorner();
            if (chrome.Corner != null) chrome.Corner.HostCloaks = true;
            chrome.OnGround = true;
            chrome.Drag(titleWords);
            // The words start TitleWordsInset in from the side gap and stop short of the buttons; the row mirrors its own
            // padding (Mirror.Display).
            // v0.6.24-beta.2 (the owner, 2026-11-16): the Close cross as far in from the dialog's end edge as the title's
            // first letter is from its start edge (TitleStart, ChromeHost.GlyphEnd).
            chrome.GlyphEnd = TitleStart;
            int end = Soft.Px(Brand.CaptionInsetEnd) + chrome.GroupWidth + Soft.Px(8);
            titleRow.Padding = new Padding(Soft.Px(TitleWordsInset), 0, end, 0);
            int grown = titleGround.Height;
            SuspendLayout();
            titleGround.Dock = DockStyle.Top;
            Controls.Add(titleGround);
            ClientSize = new Size(ClientSize.Width, ClientSize.Height + grown);
            ResumeLayout(true);
            chrome.Place();
        }

        /// The title row: a plain panel on the dialog's ground whose padding is mirrored in a mirrored dialog, as a card's is.
        internal sealed class TitleRowPanel : Panel
        {
            public override Rectangle DisplayRectangle
            {
                get { return Mirror.Display(this, base.DisplayRectangle); }
            }
        }

        protected override void WndProc(ref Message m)
        {
            if (chrome != null && chrome.Intercept(ref m, PassOn)) return;
            // Centred on the window that opened it as it is first shown (OnOwner): the caption leaves this message alone.
            if (m.Msg == WM_WINDOWPOSCHANGING && !placed) OnOwner(m.LParam);
            if (chrome == null && m.Msg == Chrome.WM_NCCALCSIZE && CalcSizeEarly(ref m)) return;
            // v0.6.26 (audit G2; the owner, 2026-11-22, "대화상자 유지"): the window it belongs to minimised under it - by a
            // person's Show desktop, or by another program - hides the windows it owns (SW_PARENTCLOSING), and WinForms ends
            // a modal dialog's loop once it is hidden, with no close asked: the dialog and what was typed in it were gone.
            // It stays where it is instead, as the setup window does (InstallerWindow), and is there with what was typed
            // when the window comes back.
            if (m.Msg == WM_SHOWWINDOW && m.WParam == IntPtr.Zero && m.LParam.ToInt64() == SW_PARENTCLOSING && Modal)
            {
                m.Result = IntPtr.Zero;
                return;
            }
            base.WndProc(ref m);
            // Shown: the owner dimmed under it (a top-level dialog only - never one the layout audit or a still lays out as a
            // child); hidden or gone: the veil with it.
            if (m.Msg == WM_SHOWWINDOW)
            {
                if (m.WParam == IntPtr.Zero) Unveil();
                else
                {
                    // At the alpha its own fade has (clear where it fades in, opaque where it does not): the two come together.
                    if (veil == null && TopLevel) veil = DialogVeil.Over(this, fadeAlpha);
                    if (cloaked) UncloakSoon();
                    // Not held off the screen (DWM refused, a still): on the screen as it is shown.
                    else CameOnNow();
                }
            }
            else if (m.Msg == WM_DESTROY) Unveil();
            // Its first paint done: everything in it painted now, then it comes on the screen in its theme.
            else if (m.Msg == WM_PAINT && cloaked && !uncloaking) Uncloak();
        }

        // ------------------------------------------------------------------ painted before it is seen
        // v0.6.24-beta.2 (live re-check 7, dark): a dialog's first frames were its unpainted window - about 120 ms of light
        // grey, then a white bar over its title and a white square at a caption button - before its dark paint. As the
        // Dashboard's own corner does (WindowCorner.Cloak, c199bf14c), a dialog is made cloaked by DWM and uncloaked once it
        // and everything in it has painted, so its first visible frame is in its theme; Windows' own opening motion is
        // left to Windows. Never for one a still takes (Soft.StillReady) nor one laid out as a child.

        [DllImport("dwmapi.dll", EntryPoint = "DwmSetWindowAttribute")]
        private static extern int DwmSetCloak(IntPtr window, int attribute, ref int value, int size);
        [DllImport("user32.dll")]
        private static extern bool RedrawWindow(IntPtr window, IntPtr rect, IntPtr region, uint flags);

        private const int WM_PAINT = 0x000F, DWMWA_CLOAK = 13;
        private const uint RDW_INVALIDATE = 0x0001, RDW_ERASE = 0x0004, RDW_UPDATENOW = 0x0100, RDW_ALLCHILDREN = 0x0080;
        private bool cloaked, uncloaking;
        private Timer uncloak;

        /// Whether the dialog is held off the screen until its first paint: for the tests.
        internal bool Cloaked { get { return cloaked; } }

        /// Whether it came on the screen only after the whole of it had been painted (Uncloak): for the tests.
        internal bool PaintedBeforeSeen { get; private set; }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            // Clear until it fades in (OpenFade): a layered window is drawn at the alpha last asked of it.
            if (fadeIn && TopLevel) SetFade(0);
            if (TopLevel && Soft.StillReady == null && !IsWindowVisible(Handle))
            {
                int on = 1;
                try { cloaked = DwmSetCloak(Handle, DWMWA_CLOAK, ref on, 4) == 0; }
                catch (Exception) { cloaked = false; }
            }
            // Its own corner's companion is held off for as long as the dialog is (Uncloak lets it go).
            if (OwnCorner != null) OwnCorner.Held = cloaked;
            // Not held off the screen (DWM refused, or a window made anew while shown): no fade, opaque at once.
            if (fadeIn && TopLevel && !cloaked) SetFade(255);
        }

        // ------------------------------------------------------------------ its own opening fade
        // v0.6.24-beta.3 (the owner, 2026-11-17, "우리 거로 하자"): a dialog opens with a fade of ours, not Windows'
        // transition - which the cloak above had taken away. Held off the screen until it and everything in it is painted,
        // it comes on fully clear and fades to opaque over brand's transition (Motion.Duration, 160 ms) on brand's curve
        // (Motion.Ease), stepped as the menus' and the tray popup's openings are (Motion.Interval); the veil over its owner
        // comes with it, step for step (v0.6.26, audit D9: it was on at its fullest at once, before the dialog's first
        // frame). With motion reduced - this product's setting, Windows' animations off, High Contrast
        // (Soft.ReduceMotion) - it is simply there, opaque, and is never layered, its veil at its fullest; never in a still,
        // a render or the audit (Soft.StillReady, a dialog laid out as a child). Its closing is left as it was: it and its
        // veil go at once. Once opaque it is an ordinary window again (WS_EX_LAYERED taken off).

        [DllImport("user32.dll")]
        private static extern bool SetLayeredWindowAttributes(IntPtr window, int key, byte alpha, int flags);
        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);
        [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
        private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

        private const int WS_EX_LAYERED = 0x00080000, GWL_EXSTYLE = -20, LWA_ALPHA = 2;
        private const uint RDW_FRAME = 0x0400;
        private bool fadeIn;
        private int fadeAlpha = 255;
        private Timer fade;
        private System.Diagnostics.Stopwatch fading;
        private double fadeMs = -1, lastStep;

        /// Whether it opens with its own fade, and its alpha now (255 once opaque, and for one that does not fade): for
        /// the tests.
        internal bool OpensWithFade { get { return fadeIn; } }
        internal int FadeAlpha { get { return fadeAlpha; } }

        private void SetFade(int alpha)
        {
            fadeAlpha = Math.Max(0, Math.Min(255, alpha));
            try { SetLayeredWindowAttributes(Handle, 0, (byte)fadeAlpha, LWA_ALPHA); }
            catch (Exception) { }
            // Its first frame anyone can see: uncloaked (seenAt) and above clear.
            if (fadeAlpha > 0 && seenAt != 0) CameOnNow();
            // v0.6.24 final: its own corner's edge and shadow fade with it - never round a dialog not yet seen.
            WindowCorner own = OwnCorner;
            if (own != null) own.Opacity(fadeAlpha);
            // v0.6.26 (audit D9): and the veil over its owner with it, step for step (DialogVeil.Fade).
            if (veil != null) veil.Fade(fadeAlpha);
        }

        /// v0.6.24 final: the dialog's own outer corner (WindowCorner), or null where it has Windows' (no title row, a
        /// dialog laid out as a child, WindowShape.Wanted false).
        internal WindowCorner OwnCorner
        {
            get { return chrome == null ? null : chrome.Corner; }
        }

        // Uncloaked, painted and clear: from here to opaque.
        private void OpenFade()
        {
            if (!fadeIn || !IsHandleCreated) return;
            fading = System.Diagnostics.Stopwatch.StartNew();
            fadeMs = -1;
            fade = new Timer();
            fade.Interval = Motion.Interval;
            fade.Tick += delegate { FadeStep(); };
            fade.Start();
        }

        private void FadeStep()
        {
            if (!IsHandleCreated || fading == null) { StopFade(); return; }
            // Re-check 10 (1 of 25, the dark Detection check's 2nd open): one frame of it unpainted - its title row and
            // caption buttons light grey, grey bands at its card's foot - at its first alpha above zero. Clear (alpha 0)
            // nothing of it shows; so before its first visible step it is painted whole once more, and DWM given that
            // picture (DwmFlush), and before every step what is waiting to be painted is painted first: it is never seen,
            // at any alpha, before its whole paint.
            if (!RepaintedBeforeVisible)
            {
                try { RedrawWindow(Handle, IntPtr.Zero, IntPtr.Zero, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW | RDW_ALLCHILDREN); }
                catch (Exception) { }
                try { DwmFlush(); }
                catch (Exception) { }
                RepaintedBeforeVisible = true;
            }
            else
            {
                try { RedrawWindow(Handle, IntPtr.Zero, IntPtr.Zero, RDW_UPDATENOW | RDW_ALLCHILDREN); }
                catch (Exception) { }
            }
            // Re-check 10: the Timeline's first visible frame was already at 63-98 % - its repaint took most of the fade's
            // time. The fade's own time starts here, once it is painted, and a step that comes late (a long paint, a busy
            // moment) moves it on by two frames at the most: it always fades from near clear.
            double now = fading.Elapsed.TotalMilliseconds;
            if (fadeMs < 0) fadeMs = 0;
            else fadeMs += Math.Min(now - lastStep, 2.0 * Motion.Interval);
            lastStep = now;
            double t = fadeMs / Math.Max(1, Motion.Duration);
            if (t < 1.0)
            {
                SetFade((int)Math.Round(255 * Motion.Ease(t)));
                return;
            }
            SetFade(255);
            // v0.6.24 final: the moment it is opaque, before the repaint below - which can take as long as the dialog's
            // paint (a slow one: 150 ms) and holds the thread, but not the screen, which has it at 255 from here.
            opaqueAt = System.Diagnostics.Stopwatch.GetTimestamp();
            StopFade();
            // Opaque: an ordinary window again, drawn whole in the same message - a window no longer layered is drawn
            // anew, and an asked-for paint would leave a frame of it unpainted.
            try
            {
                long style = GetWindowLongPtr(Handle, GWL_EXSTYLE).ToInt64();
                SetWindowLongPtr(Handle, GWL_EXSTYLE, new IntPtr(style & ~(long)WS_EX_LAYERED));
                RedrawWindow(Handle, IntPtr.Zero, IntPtr.Zero, RDW_INVALIDATE | RDW_ERASE | RDW_FRAME | RDW_UPDATENOW | RDW_ALLCHILDREN);
            }
            catch (Exception) { }
            fadeIn = false;
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmFlush();

        // v0.6.24 final: Stopwatch timestamps of the moment it came on the screen (uncloaked) and of the one it was opaque.
        private long seenAt, opaqueAt;

        /// v0.6.24 final (live re-check 4, M3): raised once, as the dialog's first frame anyone can see comes - uncloaked and,
        /// where it fades in, at its first alpha above zero (live re-check 5) - or as it is shown where it was never held
        /// off: what waits for it to be seen (the editor's wait cursor).
        internal event EventHandler CameOn;
        private bool cameOn;

        private void CameOnNow()
        {
            if (cameOn) return;
            cameOn = true;
            EventHandler came = CameOn;
            if (came != null) came(this, EventArgs.Empty);
        }

        /// v0.6.24 final: the milliseconds from the moment it came on the screen to the one its fade set it opaque, as the
        /// dialog itself recorded them (-1 until both have happened): for the tests. A test that read it from the outside, on
        /// the same thread, read it only once the repaint that follows the last step had run - about 1 run in 7, 150 ms
        /// late on a slow paint (dev CI 44753147128).
        internal double SeenToOpaque
        {
            get
            {
                if (seenAt == 0 || opaqueAt == 0 || opaqueAt < seenAt) return -1;
                return (opaqueAt - seenAt) * 1000.0 / System.Diagnostics.Stopwatch.Frequency;
            }
        }

        /// Whether it was painted whole again, and that picture handed to DWM, before its first alpha above zero: for the
        /// tests.
        internal bool RepaintedBeforeVisible { get; private set; }

        private void StopFade()
        {
            if (fade != null)
            {
                fade.Stop();
                fade.Dispose();
            }
            fade = null;
            fading = null;
        }

        // Should no paint come (a window shown and hidden at once), it comes on all the same a moment later.
        private void UncloakSoon()
        {
            if (uncloak != null) return;
            uncloak = new Timer();
            uncloak.Interval = 500;
            uncloak.Tick += delegate { Uncloak(); };
            uncloak.Start();
        }

        private void Uncloak()
        {
            if (uncloak != null)
            {
                uncloak.Stop();
                uncloak.Dispose();
                uncloak = null;
            }
            if (!cloaked || uncloaking || !IsHandleCreated) return;
            // Everything in it painted now, whatever was painted before - re-check 9 caught one frame of the first dark
            // Timeline unpainted (a white body, a black band with a white bar): not all of it was waiting to be painted at
            // its first WM_PAINT. The same when the half-second fallback comes first: never an unpainted frame.
            bool painted = false;
            uncloaking = true;
            try { painted = RedrawWindow(Handle, IntPtr.Zero, IntPtr.Zero, RDW_INVALIDATE | RDW_ERASE | RDW_UPDATENOW | RDW_ALLCHILDREN); }
            catch (Exception) { }
            finally { uncloaking = false; }
            cloaked = false;
            PaintedBeforeSeen = painted;
            int off = 0;
            try { DwmSetCloak(Handle, DWMWA_CLOAK, ref off, 4); }
            catch (Exception) { }
            seenAt = System.Diagnostics.Stopwatch.GetTimestamp();
            // With no fade it is opaque as it is seen, and on the screen now; fading, it is on the screen at its first alpha
            // above zero (SetFade) - uncloaked at 0 it is still not seen (live re-check 5: CameOn here gave the editor's
            // wait cursor back 0.12 to 0.15 s before its first frame).
            if (!fadeIn)
            {
                opaqueAt = seenAt;
                CameOnNow();
            }
            // On the screen: its own corner's companion with it, at the alpha the fade starts from (clear where it fades).
            if (OwnCorner != null) OwnCorner.Held = false;
            OpenFade();
        }

        private const int WM_SHOWWINDOW = 0x0018, WM_DESTROY = 0x0002, SW_PARENTCLOSING = 1;

        // ------------------------------------------------------------------ centred on the window that opened it

        [StructLayout(LayoutKind.Sequential)]
        private struct WINDOWPOS { public IntPtr Window, After; public int X, Y, Width, Height; public uint Flags; }

        [DllImport("user32.dll")]
        private static extern IntPtr GetWindow(IntPtr window, int command);
        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out Chrome.RECT rect);
        [DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out Chrome.RECT rect, int size);

        private const int WM_WINDOWPOSCHANGING = 0x0046, GW_OWNER = 4, DWMWA_EXTENDED_FRAME_BOUNDS = 9;
        private const uint SWP_NOSIZE = 0x0001, SWP_NOMOVE = 0x0002, SWP_SHOWWINDOW = 0x0040;
        private bool placed;

        /// The work area of the monitor the window `owner` is on, which a dialog over it is kept inside: what the tests stub.
        internal static Func<IntPtr, Rectangle> WorkAreaOf = delegate(IntPtr owner) { return Screen.FromHandle(owner).WorkingArea; };

        /// v0.6.24 (the owner, 2026-11-16: wherever the Dashboard is, its dialogs open at its middle, not the monitor's): a
        /// dialog asked to open centred on its owner (StartPosition.CenterParent) is placed as it is first shown - the last
        /// moment before it is on a screen, whatever moved it before - its visible box (DWM's frame bounds: Windows'
        /// invisible borders not counted) centred on its owner's, held inside the work area of the monitor the owner is on
        /// (Chrome.CentreOn). Only once: a dialog moved by hand stays where it is put. A dialog with no owner on the screen -
        /// none, or only WinForms' hidden taskbar owner - is left where WinForms put it (CenterScreen).
        private void OnOwner(IntPtr lParam)
        {
            if (lParam == IntPtr.Zero || !IsHandleCreated) return;
            var pos = (WINDOWPOS)Marshal.PtrToStructure(lParam, typeof(WINDOWPOS));
            if ((pos.Flags & SWP_SHOWWINDOW) == 0) return;
            placed = true;
            if (StartPosition != FormStartPosition.CenterParent || WindowState != FormWindowState.Normal || !TopLevel) return;
            try
            {
                IntPtr owner = GetWindow(Handle, GW_OWNER);
                if (owner == IntPtr.Zero || !IsWindowVisible(owner) || IsIconic(owner)) return;
                Chrome.RECT box, ownerBox;
                if (!GetWindowRect(Handle, out box) || !GetWindowRect(owner, out ownerBox)) return;
                Rectangle whole = Rectangle.FromLTRB(box.Left, box.Top, box.Right, box.Bottom);
                Rectangle seen = Seen(Handle, whole);
                var inset = new Padding(seen.Left - whole.Left, seen.Top - whole.Top, whole.Right - seen.Right, whole.Bottom - seen.Bottom);
                Size size = (pos.Flags & SWP_NOSIZE) != 0 ? whole.Size : new Size(pos.Width, pos.Height);
                var visible = new Size(Math.Max(0, size.Width - inset.Horizontal), Math.Max(0, size.Height - inset.Vertical));
                Rectangle over = Seen(owner, Rectangle.FromLTRB(ownerBox.Left, ownerBox.Top, ownerBox.Right, ownerBox.Bottom));
                Point at = Chrome.CentreOn(over, visible, WorkAreaOf(owner));
                pos.X = at.X - inset.Left;
                pos.Y = at.Y - inset.Top;
                pos.Flags &= ~SWP_NOMOVE;
                Marshal.StructureToPtr(pos, lParam, false);
            }
            catch (Exception) { /* where WinForms put it */ }
        }

        // What a person sees of `window`, whose window rectangle is `whole`: DWM's frame bounds, where DWM gives sensible
        // ones (inside `whole`, no more than 64 px in at a side); otherwise the window rectangle.
        private static Rectangle Seen(IntPtr window, Rectangle whole)
        {
            try
            {
                Chrome.RECT r;
                if (DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, out r, Marshal.SizeOf(typeof(Chrome.RECT))) != 0)
                    return whole;
                Rectangle seen = Rectangle.FromLTRB(r.Left, r.Top, r.Right, r.Bottom);
                bool sensible = seen.Width > 0 && seen.Height > 0 && whole.Contains(seen)
                             && seen.Left - whole.Left <= 64 && seen.Top - whole.Top <= 64
                             && whole.Right - seen.Right <= 64 && whole.Bottom - seen.Bottom <= 64;
                return sensible ? seen : whole;
            }
            catch (Exception) { return whole; }
        }

        // The client calculation before the title row exists (the window is being made): the caption is ours from the
        // first one, so the window is never laid out with Windows' caption.
        private bool CalcSizeEarly(ref Message m)
        {
            if (m.LParam == IntPtr.Zero) return false;
            var proposed = (Chrome.RECT)Marshal.PtrToStructure(m.LParam, typeof(Chrome.RECT));
            base.WndProc(ref m);
            var computed = (Chrome.RECT)Marshal.PtrToStructure(m.LParam, typeof(Chrome.RECT));
            Rectangle client = Chrome.ClientFor(Rectangle.FromLTRB(proposed.Left, proposed.Top, proposed.Right, proposed.Bottom),
                                                Rectangle.FromLTRB(computed.Left, computed.Top, computed.Right, computed.Bottom),
                                                false);
            var answer = new Chrome.RECT { Left = client.Left, Top = client.Top, Right = client.Right, Bottom = client.Bottom };
            Marshal.StructureToPtr(answer, m.LParam, false);
            return true;
        }

        private void PassOn(ref Message m)
        {
            base.WndProc(ref m);
        }

        private Padding OwnFrame()
        {
            // v0.6.24 final: no frame at all while the dialog's outer corner is its own (gui/SoftWindowShape.cs).
            if (chrome != null && chrome.Frameless) return Padding.Empty;
            CreateParams created = CreateParams;
            return Chrome.Frame(created.Style, created.ExStyle);
        }

        protected override Size SizeFromClientSize(Size clientSize)
        {
            return Chrome.WindowSize(clientSize, OwnFrame());
        }

        // The window made at the size its ClientSize says: Form fills it in with Windows' caption counted (Chrome.Uncaption)
        // - and with no frame at all while its outer corner is its own (v0.6.24 final).
        protected override CreateParams CreateParams
        {
            get
            {
                CreateParams created = base.CreateParams;
                Chrome.Uncaption(created, ClientSize, chrome != null && chrome.Frameless);
                if (fadeIn && TopLevel) created.ExStyle |= WS_EX_LAYERED;
                return created;
            }
        }

        protected override void SetClientSizeCore(int x, int y)
        {
            SuspendLayout();
            try
            {
                base.SetClientSizeCore(x, y);
                Size outer = SizeFromClientSize(new Size(x, y));
                if (Size != outer) Size = outer;
                // As Control.SetClientSizeCore keeps it: the client asked for, even where Form held the window to the
                // largest the screen allows (SystemInformation.MaxWindowTrackSize) - which a picture drawn at a pinned
                // scale then sizes itself past with SetWindowPos (WindowRender.OpenForRender).
                if (ClientSize != new Size(x, y)) UpdateBounds(Left, Top, Width, Height, x, y);
            }
            finally { ResumeLayout(true); }
        }

        protected override void SetBoundsCore(int x, int y, int width, int height, BoundsSpecified specified)
        {
            // Back from maximised or minimised at the size it had (ChromeHost.Restoring).
            if (chrome != null) chrome.Restoring(ref width, ref height, specified, CreateParams);
            base.SetBoundsCore(x, y, width, height, specified);
            if (IsHandleCreated) return;
            Size client = Chrome.ClientOf(Size, OwnFrame());
            if (client != ClientSize) UpdateBounds(Left, Top, Width, Height, client.Width, client.Height);
        }
    }
    /// The veil over a dialog's owner while the dialog is open (v0.6.24-beta.2, the owner 2026-11-16): the window it belongs
    /// to is dimmed under it - a dark veil, the shadow's ink at about 20 % (the theme's ink in light, its all-but-black
    /// shadow in dark, as WindowCorner's shadow takes it), over the owner's whole window in its shape. One layered popup
    /// owned by the owner, just under the dialog, that takes no input (WS_EX_TRANSPARENT, HTTRANSPARENT) and never
    /// activates (WS_EX_NOACTIVATE, MA_NOACTIVATE); none at all in High Contrast, in a still (Soft.StillReady) or for a
    /// dialog laid out as a child (the layout audit, WindowRender). A dialog opened from a dialog dims its own owner, the
    /// dialog under it.
    /// v0.6.26 (audit D9): it comes with the dialog's own fade, step for step - at the dialog's alpha of its fullest
    /// (Fade, from SoftDialog.SetFade), so clear while the dialog is, and at its fullest at once where the dialog has no
    /// fade (motion reduced) - and goes as the dialog goes, at once, as the dialog's closing is.
    /// v0.6.26 (audit D10): its shape is the owner's edge pixel by pixel - each pixel dimmed by how much of it is the
    /// window's: under the owner's own corner (WindowCorner.EdgeNow) its anti-aliased edge too, which the hard region left
    /// undimmed; Windows' round corner on Windows 11 (8 px at 100 %) anti-aliased the same way; square when maximised and on
    /// Windows 10. A window of another shape (a region of its own, no corner of ours) keeps that region.
    /// v0.6.26 (fourth-round audit C3): where no pixel of it is part-covered - maximised, Windows 10, a region of the
    /// owner's own - it is one colour at one alpha, so it is drawn so: Windows' constant alpha (SetLayeredWindowAttributes)
    /// over its ink, as before D10, and no picture of the owner's whole size is made (a maximised Dashboard on a 4K screen
    /// took 44 ms and about 61 MB on every dialog's opening for it). Its look is the picture's, at every step of the fade.
    internal sealed class DialogVeil : NativeWindow, IDisposable
    {
        [DllImport("user32.dll")]
        private static extern IntPtr GetWindow(IntPtr window, int command);
        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool IsIconic(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool IsZoomed(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out Chrome.RECT rect);
        [DllImport("user32.dll")]
        private static extern int GetWindowRgn(IntPtr window, IntPtr region);
        [DllImport("user32.dll")]
        private static extern int SetWindowRgn(IntPtr window, IntPtr region, bool redraw);
        [DllImport("user32.dll")]
        private static extern bool SetWindowPos(IntPtr window, IntPtr after, int x, int y, int width, int height, uint flags);
        [DllImport("user32.dll")]
        private static extern int GetDpiForWindow(IntPtr window);
        [DllImport("user32.dll")]
        private static extern IntPtr GetDC(IntPtr window);
        [DllImport("user32.dll")]
        private static extern int ReleaseDC(IntPtr window, IntPtr dc);
        [DllImport("user32.dll")]
        private static extern bool SetLayeredWindowAttributes(IntPtr window, int key, byte alpha, int flags);
        [DllImport("user32.dll")]
        private static extern bool UpdateWindow(IntPtr window);
        [DllImport("user32.dll")]
        private static extern bool UpdateLayeredWindow(IntPtr window, IntPtr screen, ref VeilPoint at, ref VeilSize size, IntPtr source,
                                                       ref VeilPoint from, int key, ref VeilBlend blend, int flags);
        [DllImport("gdi32.dll")]
        private static extern IntPtr CreateRectRgn(int left, int top, int right, int bottom);
        [DllImport("gdi32.dll")]
        private static extern bool DeleteObject(IntPtr item);
        [DllImport("gdi32.dll")]
        private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")]
        private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")]
        private static extern IntPtr SelectObject(IntPtr dc, IntPtr item);
        [DllImport("gdi32.dll")]
        private static extern IntPtr CreateDIBSection(IntPtr dc, ref VeilBitmapInfo info, int usage, out IntPtr bits,
                                                      IntPtr section, int offset);
        [DllImport("dwmapi.dll")]
        private static extern int DwmGetWindowAttribute(IntPtr window, int attribute, out Chrome.RECT value, int size);
        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        [StructLayout(LayoutKind.Sequential)]
        private struct VeilPoint { public int X, Y; }
        [StructLayout(LayoutKind.Sequential)]
        private struct VeilSize { public int Width, Height; }
        [StructLayout(LayoutKind.Sequential, Pack = 1)]
        private struct VeilBlend { public byte Op, Flags, Alpha, Format; }
        [StructLayout(LayoutKind.Sequential)]
        private struct VeilBitmapInfo
        {
            public int Size, Width, Height;
            public short Planes, BitCount;
            public int Compression, SizeImage, XPelsPerMeter, YPelsPerMeter, ClrUsed, ClrImportant;
        }

        private const int GW_OWNER = 4, ERROR = 0, NULLREGION = 1, ULW_ALPHA = 2, AC_SRC_ALPHA = 1, LWA_ALPHA = 2;
        private const int WS_POPUP = unchecked((int)0x80000000);
        private const int WS_EX_LAYERED = 0x00080000, WS_EX_TRANSPARENT = 0x00000020, WS_EX_TOOLWINDOW = 0x00000080,
                          WS_EX_NOACTIVATE = 0x08000000;
        private const int WM_NCHITTEST = 0x0084, WM_MOUSEACTIVATE = 0x0021, MA_NOACTIVATE = 3, WM_ERASEBKGND = 0x0014;
        private const uint SWP_NOACTIVATE = 0x0010, SWP_SHOWWINDOW = 0x0040;
        private const int DWMWA_TRANSITIONS_FORCEDISABLED = 3, DWMWA_EXTENDED_FRAME_BOUNDS = 9;

        /// How dark the veil is: 20 % of the shadow's ink in light. In dark (live re-check 7, 2026-11-17, 150 %) 20 % took the
        /// dark Dashboard's mean grey only from 37.5 to 32 and read as undimmed, where light went from 234 to 192 - a
        /// luminance ratio of 1.56 (Y 0.823 / 0.527). The dark strength is the one that gives the dark Dashboard that ratio:
        /// over its measured mean of 37.5 (Y 0.0191) and the dark shadow's ink (about 10, from the 20 % reading:
        /// (32 - 0.8 x 37.5) / 0.2), a grey of 28.9 (Y 0.0122) asks (37.5 - 28.9) / (37.5 - 10) = 0.31 - so 0.32, about
        /// 28.7 grey, a ratio of 1.57.
        internal const double Strength = 0.20, DarkStrength = 0.32;

        /// The strength in the theme the window is drawn in.
        internal static double StrengthNow { get { return Palette.Dark ? DarkStrength : Strength; } }

        /// Its alpha at its fullest in the theme the window is drawn in: 51 in light, 82 in dark. What a veil comes to, and
        /// what a picture of a dialog over the window lays (WindowRender.PaintVeil).
        internal static byte FullNow { get { return (byte)Math.Round(255 * StrengthNow); } }

        /// Off for every veil from here on (a probe that wants none); on in every window a person opens.
        internal static bool Enabled = true;

        private readonly Color colour;
        private readonly byte full;
        private byte fade;
        private Point place;
        private Size size;
        // Each pixel's coverage, 0 to 255, or null where every pixel is wholly the owner's (Plain).
        private byte[] cover;
        private IntPtr memory, bitmap, kept;

        /// The owner it dims, whether it took a shape (the owner's edge, Windows' round corner or a region), its colour,
        /// the alpha a pixel wholly the owner's has now and at its fullest: for the tests.
        internal IntPtr Owner { get; private set; }
        internal bool Shaped { get; private set; }
        internal byte Alpha { get { return (byte)Math.Round(full * fade / 255.0); } }
        internal byte Full { get { return full; } }
        internal Color Colour { get { return colour; } }

        /// The dialog's fade it follows now, 0 to 255: for the tests.
        internal byte Following { get { return fade; } }

        /// Whether every pixel of it is wholly the owner's, so it is one colour at one alpha (Windows' constant alpha), and
        /// whether a picture of it was made (UpdateLayeredWindow's): for the tests.
        internal bool Plain { get { return cover == null; } }
        internal bool Pictured { get { return memory != IntPtr.Zero; } }

        /// How much of the owner's pixel (x, y), in the owner's window, the veil dims at its fullest, 0 to 255 (its edge's
        /// coverage), or -1 outside it: for the tests.
        internal int Coverage(int x, int y)
        {
            if (x < 0 || y < 0 || x >= size.Width || y >= size.Height) return -1;
            return cover == null ? 255 : cover[y * size.Width + x];
        }

        /// A veil over the owner of `dialog`, which is being shown now, or null where there is to be none - at `alpha` of
        /// its fullest, the dialog's own fade now (255 where it has none).
        internal static DialogVeil Over(Form dialog, int alpha = 255)
        {
            try
            {
                if (!Enabled || dialog == null || !dialog.TopLevel || !dialog.IsHandleCreated) return null;
                if (Palette.Contrast || Soft.StillReady != null) return null;
                IntPtr owner = GetWindow(dialog.Handle, GW_OWNER);
                if (owner == IntPtr.Zero || !IsWindowVisible(owner) || IsIconic(owner)) return null;
                return new DialogVeil(owner, dialog.Handle, alpha);
            }
            catch (Exception)
            {
                return null;
            }
        }

        /// The colour of the veil: the shadow's ink (WindowCorner.Shade), never a light one that would glow.
        internal static Color Ink()
        {
            return Palette.Dark ? Tokens.ShadowDark : Palette.Ink;
        }

        private DialogVeil(IntPtr owner, IntPtr dialog, int alpha)
        {
            Owner = owner;
            colour = Ink();
            full = FullNow;
            fade = (byte)Math.Max(0, Math.Min(255, alpha));
            Rectangle bounds;
            IntPtr region;
            cover = Shape(owner, out bounds, out region);
            Shaped = region != IntPtr.Zero || HasEdge(cover);
            place = bounds.Location;
            size = bounds.Size;
            var made = new CreateParams();
            made.Caption = "";
            made.Style = WS_POPUP;
            made.ExStyle = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            made.Parent = owner;
            made.X = bounds.X;
            made.Y = bounds.Y;
            made.Width = bounds.Width;
            made.Height = bounds.Height;
            CreateHandle(made);
            // Its own fade, never Windows' opening motion for a window.
            int off = 1;
            try { DwmSetWindowAttribute(Handle, DWMWA_TRANSITIONS_FORCEDISABLED, ref off, 4); }
            catch (Exception) { }
            if (region != IntPtr.Zero && SetWindowRgn(Handle, region, false) == 0)
            {
                DeleteObject(region);
                Shaped = HasEdge(cover);
            }
            // Its picture, made once - the veil's ink at each pixel's coverage of its fullest - and drawn at the dialog's
            // alpha now, before the dialog's first frame; where it is plain, its ink at that alpha, painted as it shows.
            if (cover != null) Picture();
            Draw();
            // Just under the dialog, over the owner and whatever else the owner holds.
            SetWindowPos(Handle, dialog, bounds.X, bounds.Y, bounds.Width, bounds.Height, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            if (cover == null)
            {
                try { UpdateWindow(Handle); }
                catch (Exception) { }
            }
        }

        /// v0.6.26 (audit D9): the dialog's fade has reached `alpha` (0 to 255): the veil drawn at that much of its fullest.
        internal void Fade(int alpha)
        {
            byte now = (byte)Math.Max(0, Math.Min(255, alpha));
            if (now == fade) return;
            fade = now;
            Draw();
        }

        private static bool HasEdge(byte[] cover)
        {
            return cover != null && cover.Length > 0 && cover[0] < 255;
        }

        // The veil's ink, premultiplied at each pixel's coverage of its fullest, in a bitmap of the owner's size.
        private void Picture()
        {
            if (size.Width <= 0 || size.Height <= 0) return;
            var info = new VeilBitmapInfo();
            info.Size = Marshal.SizeOf(typeof(VeilBitmapInfo));
            info.Width = size.Width;
            info.Height = -size.Height;
            info.Planes = 1;
            info.BitCount = 32;
            IntPtr screen = GetDC(IntPtr.Zero);
            try
            {
                memory = CreateCompatibleDC(screen);
                IntPtr bits;
                bitmap = CreateDIBSection(screen, ref info, 0, out bits, IntPtr.Zero, 0);
                if (memory == IntPtr.Zero || bitmap == IntPtr.Zero || bits == IntPtr.Zero) { Free(); return; }
                kept = SelectObject(memory, bitmap);
                var pixels = new int[size.Width * size.Height];
                var ink = new int[256];
                for (int c = 0; c < 256; c++)
                {
                    int a = (int)Math.Round(full * c / 255.0);
                    ink[c] = a << 24 | (colour.R * a / 255) << 16 | (colour.G * a / 255) << 8 | colour.B * a / 255;
                }
                for (int i = 0; i < pixels.Length; i++) pixels[i] = ink[cover[i]];
                Marshal.Copy(pixels, 0, bits, pixels.Length);
            }
            finally { ReleaseDC(IntPtr.Zero, screen); }
        }

        // On the screen at `fade` of its picture - or, plain, its ink at that much of its fullest (Alpha), as the picture's
        // wholly covered pixels are.
        private void Draw()
        {
            if (Handle == IntPtr.Zero) return;
            if (cover == null)
            {
                try { SetLayeredWindowAttributes(Handle, 0, Alpha, LWA_ALPHA); }
                catch (Exception) { }
                return;
            }
            if (memory == IntPtr.Zero) return;
            var at = new VeilPoint { X = place.X, Y = place.Y };
            var dimensions = new VeilSize { Width = size.Width, Height = size.Height };
            var from = new VeilPoint();
            var blend = new VeilBlend { Op = 0, Flags = 0, Alpha = fade, Format = AC_SRC_ALPHA };
            IntPtr screen = GetDC(IntPtr.Zero);
            try { UpdateLayeredWindow(Handle, screen, ref at, ref dimensions, memory, ref from, 0, ref blend, ULW_ALPHA); }
            catch (Exception) { }
            finally { ReleaseDC(IntPtr.Zero, screen); }
        }

        private void Free()
        {
            if (memory != IntPtr.Zero && kept != IntPtr.Zero) SelectObject(memory, kept);
            if (bitmap != IntPtr.Zero) DeleteObject(bitmap);
            if (memory != IntPtr.Zero) DeleteDC(memory);
            memory = bitmap = kept = IntPtr.Zero;
        }

        // The owner's window on the screen and how much of each of its pixels is the window's, 0 to 255 - null where every
        // pixel is wholly its (maximised, Windows 10, a region of its own: Plain); `region` a region of its own the veil
        // takes too (a window shaped otherwise than by a corner of ours), else IntPtr.Zero.
        private static byte[] Shape(IntPtr owner, out Rectangle bounds, out IntPtr region)
        {
            region = IntPtr.Zero;
            Chrome.RECT rect;
            GetWindowRect(owner, out rect);
            bounds = Rectangle.FromLTRB(rect.Left, rect.Top, rect.Right, rect.Bottom);
            // A corner of its own: its edge, pixel by pixel - its region holds only the pixels wholly the window's, and the
            // companion paints the rest (WindowShape.Edge.Own).
            var form = Control.FromHandle(owner) as Form;
            WindowCorner corner = form == null ? null : WindowCorner.Of(form);
            WindowShape.Edge edge = corner == null ? null : corner.EdgeNow();
            if (edge != null && edge.Width == bounds.Width && edge.Height == bounds.Height)
            {
                int tw = Math.Max(0, Math.Min(edge.Tile, bounds.Width)), th = Math.Max(0, Math.Min(edge.Tile, bounds.Height));
                var tile = new byte[tw * th];
                bool partial = false;
                for (int y = 0; y < th; y++)
                    for (int x = 0; x < tw; x++)
                    {
                        tile[y * tw + x] = (byte)Math.Round(255 * Math.Max(0.0, Math.Min(1.0, edge.CoverOuter(x, y))));
                        if (tile[y * tw + x] < 255) partial = true;
                    }
                if (!partial) return null;
                var covered = Whole(bounds.Size);
                for (int y = 0; y < th; y++)
                    for (int x = 0; x < tw; x++)
                        Corners(covered, bounds.Size, x, y, tile[y * tw + x]);
                return covered;
            }
            // Another shape of its own: that region, whole.
            IntPtr own = CreateRectRgn(0, 0, 0, 0);
            int kind = GetWindowRgn(owner, own);
            if (kind != ERROR && kind != NULLREGION)
            {
                region = own;
                return null;
            }
            DeleteObject(own);
            // Windows' frame: what shows of the window, without the resize border it keeps out of sight.
            Chrome.RECT shown;
            try
            {
                if (DwmGetWindowAttribute(owner, DWMWA_EXTENDED_FRAME_BOUNDS, out shown, Marshal.SizeOf(typeof(Chrome.RECT))) == 0 &&
                    shown.Right > shown.Left && shown.Bottom > shown.Top)
                    bounds = Rectangle.FromLTRB(shown.Left, shown.Top, shown.Right, shown.Bottom);
            }
            catch (Exception) { }
            // Windows 11 rounds a window that is not maximised, 8 px at 100 % (DWMWCP_ROUND): that circle's coverage.
            if (!WindowShape.Windows11 || IsZoomed(owner)) return null;
            var whole = Whole(bounds.Size);
            int dpi = 96;
            try { dpi = Math.Max(96, GetDpiForWindow(owner)); }
            catch (Exception) { }
            double r = 8.0 * dpi / 96.0;
            int reach = (int)Math.Ceiling(r);
            for (int y = 0; y < reach && y < bounds.Height; y++)
                for (int x = 0; x < reach && x < bounds.Width; x++)
                    Corners(whole, bounds.Size, x, y, (byte)Math.Round(255 * Round(r, x, y)));
            return whole;
        }

        private static byte[] Whole(Size size)
        {
            var whole = new byte[Math.Max(0, size.Width) * Math.Max(0, size.Height)];
            for (int i = 0; i < whole.Length; i++) whole[i] = 255;
            return whole;
        }

        // `value` at the top-left pixel (x, y) and its mirror images at the other three corners.
        private static void Corners(byte[] cover, Size size, int x, int y, byte value)
        {
            int w = size.Width, h = size.Height;
            if (w <= 0 || h <= 0) return;
            cover[y * w + x] = value;
            cover[y * w + (w - 1 - x)] = value;
            cover[(h - 1 - y) * w + x] = value;
            cover[(h - 1 - y) * w + (w - 1 - x)] = value;
        }

        // How much of the corner pixel (x, y) a circle of radius `r` about (r, r) covers: 4 by 4 samples.
        private static double Round(double r, int x, int y)
        {
            int inside = 0;
            for (int i = 0; i < 4; i++)
                for (int j = 0; j < 4; j++)
                {
                    double u = x + (i + 0.5) / 4.0, v = y + (j + 0.5) / 4.0;
                    if (u >= r || v >= r || (u - r) * (u - r) + (v - r) * (v - r) <= r * r) inside++;
                }
            return inside / 16.0;
        }

        protected override void WndProc(ref Message m)
        {
            if (m.Msg == WM_NCHITTEST)
            {
                m.Result = (IntPtr)Chrome.HTTRANSPARENT;
                return;
            }
            if (m.Msg == WM_MOUSEACTIVATE)
            {
                m.Result = (IntPtr)MA_NOACTIVATE;
                return;
            }
            // Plain: its ink, which Windows lays at Alpha (Draw).
            if (m.Msg == WM_ERASEBKGND && cover == null && m.WParam != IntPtr.Zero)
            {
                try
                {
                    using (Graphics g = Graphics.FromHdc(m.WParam)) g.Clear(colour);
                }
                catch (Exception) { }
                m.Result = (IntPtr)1;
                return;
            }
            base.WndProc(ref m);
        }

        public void Dispose()
        {
            if (Handle != IntPtr.Zero) DestroyHandle();
            Free();
        }
    }
}
