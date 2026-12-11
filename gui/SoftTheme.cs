// Codex Auto Resume - the window's vocabulary: its theme, its colours, its sizes and its motion.
//
// Everything below is read from gui/Brand.cs, which is generated from the Python palette, so
// this window, the panel in Codex and the notification-area popup cannot end up different
// colours or different speeds. Nothing here paints; it says what painting is allowed to use.

using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Drawing2D;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Windows.Forms;

namespace AntigravityAutoResume
{
    /// Which theme the window is drawn in.
    ///
    /// The Theme setting is "system", "light" or "dark". "system" follows Windows' app mode -
    /// HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize, AppsUseLightTheme: 0 is
    /// dark, anything else or nothing is light - and High Contrast wins over every choice. The
    /// answer is one of "light", "dark" and "contrast", and it is decided once, as the window opens.
    internal static class Theme
    {
        internal const string System = "system";
        internal const string Light = "light";
        internal const string Dark = "dark";
        internal const string Contrast = "contrast";

        private const string PersonalizeKey = @"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

        /// The most a settings file may hold and still be read: settings.MAX_SETTINGS_BYTES.
        internal const int MaxSettingsBytes = 4 * 1024 * 1024;

        /// v0.6.10's fourth design, which the settings layer reads as Soft with Reduce motion on
        /// (settings.FOLDED_DESIGN, settings._fold_design) - a name the window reads in a stored file, never draws.
        internal const string FoldedDesign = "still";

        private const int SPI_GETHIGHCONTRAST = 0x0042;
        private const int HCF_HIGHCONTRASTON = 0x0001;

        [StructLayout(LayoutKind.Sequential)]
        private struct HighContrastInfo
        {
            internal int Size;
            internal int Flags;
            internal IntPtr DefaultScheme;
        }

        [DllImport("user32.dll", EntryPoint = "SystemParametersInfoW")]
        private static extern bool SystemParametersInfo(int action, int parameter, ref HighContrastInfo info, int update);

        /// The Theme preference the window opened with; set once, by Program.Main.
        internal static string Opened = System;

        /// A stored Theme preference as the settings layer reads it: "light" or "dark" exactly, and
        /// "system" for anything else - a missing value, another case, another type.
        internal static string Preference(object value)
        {
            string text = value as string;
            return text == Light || text == Dark ? text : System;
        }

        /// The theme a window draws in. Pure, so the rule can be checked without a window.
        /// `appsUseLightTheme` is the registry value, or -1 when there is none.
        internal static string Resolve(string preference, int appsUseLightTheme, bool highContrast)
        {
            if (highContrast) return Contrast;
            string chosen = Preference(preference);
            if (chosen != System) return chosen;
            return appsUseLightTheme == 0 ? Dark : Light;
        }

        /// Windows' app mode as the registry holds it, or -1 when it cannot be read.
        internal static int AppsUseLightTheme()
        {
            try
            {
                using (Microsoft.Win32.RegistryKey key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(PersonalizeKey))
                {
                    object value = key == null ? null : key.GetValue("AppsUseLightTheme");
                    if (value is int) return (int)value;
                }
            }
            catch (Exception) { }
            return -1;
        }

        /// The theme this machine gives a preference right now.
        internal static string Current(string preference)
        {
            return Resolve(preference, AppsUseLightTheme(), ContrastOn());
        }

        /// Whether High Contrast is on as the window reads it - for Current, and for Palette's first theme:
        /// Windows, asked now (HighContrast). The window never sets it. It is the one input a probe stands its
        /// own answer in, so what follows from it is tested alike on every machine - on one with High Contrast
        /// on, every step of a theme change was skipped - and never by changing Windows' own setting. Null
        /// reads as Windows.
        internal static Func<bool> HighContrastOn = HighContrast;

        /// High Contrast as the window reads it (HighContrastOn).
        internal static bool ContrastOn()
        {
            Func<bool> on = HighContrastOn;
            return on != null ? on() : HighContrast();
        }

        /// Whether High Contrast is on, asked of Windows now. Not SystemInformation.HighContrast: .NET keeps
        /// that from its first read until its own hidden window has handled the change, and the window's
        /// WM_SETTINGCHANGE for turning High Contrast on is handled first (SettingsForm.WndProc) - asked
        /// there, it answered with the old value, and the window kept its colours under High Contrast.
        internal static bool HighContrast()
        {
            try
            {
                var info = new HighContrastInfo();
                info.Size = Marshal.SizeOf(typeof(HighContrastInfo));
                info.Flags = 0;
                info.DefaultScheme = IntPtr.Zero;
                if (SystemParametersInfo(SPI_GETHIGHCONTRAST, info.Size, ref info, 0))
                    return (info.Flags & HCF_HIGHCONTRASTON) != 0;
            }
            catch (Exception) { /* Windows could not be asked: .NET's copy, stale only while a change is on its way */ }
            return SystemInformation.HighContrast;
        }

        /// The Theme and Design preferences an installation's settings store, read from its settings file
        /// before anything is drawn: the bridge that reads it properly takes a Python start, and every colour
        /// is decided before the first control exists. The first settings read through the bridge
        /// confirms it (SettingsForm.Observe), so the file is read exactly as settings.load reads it for
        /// the bridge: no more than MaxSettingsBytes, UTF-8 with no byte order mark and no invalid byte,
        /// and one JSON value with nothing after it. Any other file is the defaults to the settings layer,
        /// so it is "system" and "soft" here too, as is no file at all - a file the two read differently
        /// opened the window in one theme and had its first read reopen it in the other, every time it was
        /// opened. v0.6.10: the design is read in the same parse as the theme, never in a second read of its
        /// own, so the two can never come from two versions of the file. v0.6.11: Reduce motion too, as
        /// settings.load has it - true exactly, or a stored Still (FoldedDesign), whatever stands beside it - so a
        /// window that opens on a Still, or on Reduce motion, holds its motion from its first frame and not only
        /// once the bridge's settings read has come back (SettingsPage.AdoptSettings).
        internal static void Stored(string root, out string theme, out string design, out bool reduceMotion)
        {
            theme = System;
            design = Brand.DesignDefault;
            reduceMotion = false;
            try
            {
                var file = new FileInfo(Path.Combine(Path.Combine(root, "config"), "settings.json"));
                if (!file.Exists || file.Length > MaxSettingsBytes) return;
                string text = new UTF8Encoding(false, true).GetString(File.ReadAllBytes(file.FullName));
                if (text.Length > 0 && text[0] == '\uFEFF') return;
                var map = Json.ParseDocument(text) as Dictionary<string, object>;
                if (map == null) return;
                object value;
                string storedTheme = map.TryGetValue("theme", out value) ? Preference(value) : System;
                string storedDesign = Brand.DesignDefault;
                bool storedMotion = map.TryGetValue("reduce_motion", out value) && Equals(value, true);
                if (map.TryGetValue("design", out value))
                {
                    storedDesign = Design.Preference(value);
                    if (Equals(value, FoldedDesign)) storedMotion = true;
                }
                theme = storedTheme;
                design = storedDesign;
                reduceMotion = storedMotion;
            }
            catch (Exception)
            {
                theme = System;
                design = Brand.DesignDefault;
                reduceMotion = false;
            }
        }
    }

    /// Windows' text size (v0.6.11): Settings > Accessibility > Text size, "Make text bigger", as a factor from 1 to
    /// 2.25. Read where Windows keeps it - HKCU\Software\Microsoft\Accessibility, TextScaleFactor, a percentage from
    /// 100 to 225 - and never written; nothing there, or anything outside that range, is 1. The notification-area
    /// popup and its card read the same value (win/textsize.py), and the panel in Codex is served it, so the four are
    /// one size. The window is drawn larger by it as a whole - its words and everything that holds them, as a larger
    /// display scale draws it - which is what keeps any of it from being cut: the layout at every scaling is the one
    /// tests/test_gui_layout.py measures. It is decided once, as the window opens, and never larger than lets the
    /// window at its narrowest fit the screen it opens on (Fitting).
    internal static class TextScale
    {
        internal const string Key = @"Software\Microsoft\Accessibility";
        internal const string Value = "TextScaleFactor";
        /// Windows' message font at 100%: 9 pt, in every language Windows ships.
        internal const float NormalPoints = 9f;
        /// What the screen has to hold, in logical pixels, frames included: the window at its narrowest (SettingsForm's
        /// MinimumSize, 800 by 420) and its tallest dialog (a conversation's message, 520 high). v0.6.24: that dialog with
        /// everything it is - 520, its body card's 29 (DialogCardGrowth), its title's strip, 42 (v0.6.24-beta.2: a row on
        /// the dialog's ground as tall as a caption button, 26, with 8 above and below it: SoftDialog.BuildTitle; the title
        /// card of the beta took 62, and 619 here) and the frame below it, 8 - and no title bar of Windows' (it was 568 with one).
        internal const int NarrowestWidth = 816, NarrowestHeight = 599;

        /// Windows' text size now, as a factor (Factor).
        internal static double Read()
        {
            try
            {
                using (Microsoft.Win32.RegistryKey key = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(Key))
                {
                    object value = key == null ? null : key.GetValue(Value);
                    if (value is int) return Factor((int)value);
                }
            }
            catch (Exception) { /* Windows could not be asked: text at its usual size */ }
            return 1.0;
        }

        /// A TextScaleFactor percentage as a factor: 100 to 225 as itself, anything else as 1. Pure.
        internal static double Factor(int percent)
        {
            return percent < 100 || percent > 225 ? 1.0 : percent / 100.0;
        }

        /// The text size the window opens at: `text`, but no larger than lets the window at its narrowest fit `work`,
        /// the work area of the screen it opens on, at the display's `scale`; never below 1. Pure.
        internal static double Fitting(double text, Size work, double scale)
        {
            double size = text > 1.0 ? text : 1.0;
            if (work.Width > 0 && work.Height > 0 && scale > 0)
                size = Math.Min(size, Math.Min(work.Width / (scale * NarrowestWidth), work.Height / (scale * NarrowestHeight)));
            return Math.Max(1.0, size);
        }

        /// `font` - Windows' message font - at text size `drawn`, where Windows' own text size is `read`. Windows may
        /// have made the message font `read` times larger itself (its size is then 9 pt times `read`), and a font made
        /// larger twice would be larger than what holds it; so that one is taken back to its usual size first. At 1
        /// it is `font` itself. Pure.
        internal static Font Apply(Font font, double read, double drawn)
        {
            float usual = font.SizeInPoints;
            if (read > 1.0 && Math.Abs(usual - NormalPoints * read) < 0.3) usual = (float)(usual / read);
            float size = (float)(usual * Math.Max(1.0, drawn));
            if (Math.Abs(size - font.SizeInPoints) < 0.01f) return font;
            return new Font(font.FontFamily, size, font.Style, GraphicsUnit.Point);
        }
    }

    /// Which face a language is set in (v0.6.11): win/typeface.py's rule, asked of GDI the same way. Windows' UI
    /// font, this window's own, is Segoe UI on an English Windows and an East Asian face on an East Asian one, which
    /// has every letter of the languages v0.6.10 spoke but not of every one v0.6.11 adds - Malgun Gothic has no ế,
    /// ї, ą or ş. A letter the face lacks is drawn from a face linked to it, in that face's shape and weight: one
    /// word in two faces. So a language whose letters the window's font does not all have, and Segoe UI does, is set
    /// in Segoe UI, as on every Windows set to that language and as the popup, the card and the panel set it.
    internal static class Typeface
    {
        internal const string Segoe = "Segoe UI";
        private const uint MarkMissing = 0x1;           // GGI_MARK_NONEXISTING_GLYPHS
        private const ushort NoGlyph = 0xFFFF;
        private static readonly Dictionary<string, string> lacking = new Dictionary<string, string>();

        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr gdiObject);
        [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr gdiObject);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr CreateFontW(int height, int width, int escapement, int orientation, int weight,
            uint italic, uint underline, uint strikeOut, uint charSet, uint outPrecision, uint clipPrecision,
            uint quality, uint pitchAndFamily, string face);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern uint GetGlyphIndicesW(IntPtr dc, string text, int count, [Out] ushort[] glyphs, uint flags);

        /// Every character of a catalog's words that is drawn - no white space, control or format character - once
        /// each, in order (typeface.letters). Pure.
        internal static string Letters(Dictionary<string, object> strings)
        {
            var found = new SortedSet<char>();
            if (strings != null)
                foreach (object value in strings.Values)
                {
                    string text = value as string;
                    if (text == null) continue;
                    foreach (char c in text)
                    {
                        if (char.IsWhiteSpace(c) || char.IsSurrogate(c)) continue;
                        var category = char.GetUnicodeCategory(c);
                        if (category == System.Globalization.UnicodeCategory.Control ||
                            category == System.Globalization.UnicodeCategory.Format) continue;
                        found.Add(c);
                    }
                }
            var letters = new char[found.Count];
            found.CopyTo(letters);
            return new string(letters);
        }

        /// The characters of `text` the face `family` has no glyph of its own for - not one it would borrow through a
        /// font link; "" when Windows cannot be asked. Asked once per face and text.
        internal static string Lacks(string family, string text)
        {
            if (string.IsNullOrEmpty(family) || string.IsNullOrEmpty(text)) return "";
            string key = family + "\n" + text;
            lock (lacking)
            {
                string known;
                if (lacking.TryGetValue(key, out known)) return known;
                string missing = "";
                try
                {
                    IntPtr dc = CreateCompatibleDC(IntPtr.Zero);
                    if (dc != IntPtr.Zero)
                    {
                        try
                        {
                            IntPtr font = CreateFontW(-12, 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, family);
                            if (font != IntPtr.Zero)
                            {
                                IntPtr previous = SelectObject(dc, font);
                                try
                                {
                                    var glyphs = new ushort[text.Length];
                                    if (GetGlyphIndicesW(dc, text, text.Length, glyphs, MarkMissing) != 0xFFFFFFFF)
                                    {
                                        var lacked = new StringBuilder();
                                        for (int i = 0; i < text.Length; i++)
                                            if (glyphs[i] == NoGlyph) lacked.Append(text[i]);
                                        missing = lacked.ToString();
                                    }
                                }
                                finally
                                {
                                    SelectObject(dc, previous);
                                    DeleteObject(font);
                                }
                            }
                        }
                        finally { DeleteDC(dc); }
                    }
                }
                catch (Exception) { missing = ""; }
                lacking[key] = missing;
                return missing;
            }
        }

        /// The face Windows sets each language with a script face of its own in, on a Windows set to that language
        /// (v0.6.17, #48; typeface.SCRIPT_FACES, the popup's, the card's and the panel's table too). Thai (v0.6.23) is set
        /// in Leelawadee UI, as Windows sets it: Segoe UI has no Thai letters.
        internal static readonly Dictionary<string, string> ScriptFaces = new Dictionary<string, string>
        {
            { "ko", "Malgun Gothic" }, { "ja", "Yu Gothic UI" }, { "zh-CN", "Microsoft YaHei UI" }, { "zh-TW", "Microsoft JhengHei UI" },
            { "th", "Leelawadee UI" },
        };

        /// Whether this machine has the face `family` itself (typeface.installed): GDI+ refuses a family it does not have.
        internal static bool Installed(string family)
        {
            if (string.IsNullOrEmpty(family)) return false;
            try
            {
                using (new FontFamily(family)) return true;
            }
            catch (ArgumentException) { return false; }
        }

        /// The window's font for the words `strings` of the language `language` (typeface.language_face): the language's
        /// own script face (ScriptFaces) at `font`'s size and style where this machine has it - as on a Windows set to
        /// that language, whatever Windows' UI font is here - and otherwise For(font, strings), as before v0.6.17. Until
        /// then Japanese on an English Windows was set in Segoe UI with every kana and kanji borrowed through a font
        /// link, measured and drawn that way, and a click on the Advanced page waited seconds for those measurements.
        internal static Font ForLanguage(Font font, Dictionary<string, object> strings, string language)
        {
            string own;
            if (font != null && language != null && ScriptFaces.TryGetValue(language, out own) && Installed(own))
            {
                try
                {
                    using (var family = new FontFamily(own))
                        if (string.Equals(font.FontFamily.Name, family.Name, StringComparison.OrdinalIgnoreCase)) return font;
                    return new Font(own, font.SizeInPoints, font.Style, GraphicsUnit.Point);
                }
                catch (ArgumentException) { /* gone since it was asked: as before */ }
            }
            return For(font, strings);
        }

        /// The window's font for the words `strings`: `font` when its face has every letter of them, or when Segoe UI
        /// lacks one too (a script with a face of its own); Segoe UI at its size and style otherwise
        /// (typeface.face_for). On an English Windows it is always `font`.
        internal static Font For(Font font, Dictionary<string, object> strings)
        {
            if (font == null || string.Equals(font.FontFamily.Name, Segoe, StringComparison.OrdinalIgnoreCase)) return font;
            string text = Letters(strings);
            if (text.Length == 0 || Lacks(font.FontFamily.Name, text).Length == 0 || Lacks(Segoe, text).Length > 0)
                return font;
            try
            {
                var whole = new Font(Segoe, font.SizeInPoints, font.Style, GraphicsUnit.Point);
                if (string.Equals(whole.FontFamily.Name, Segoe, StringComparison.OrdinalIgnoreCase)) return whole;
                whole.Dispose();
            }
            catch (ArgumentException) { /* no Segoe UI: the font it was */ }
            return font;
        }
    }

    /// Which design the window is drawn in (v0.6.10): the Design setting, which says what is drawn
    /// (brand/design.py, read through Brand's Design rules) and never what moves - Soft.ReduceMotion says that.
    /// It is independent of the theme, so each design is drawn light or dark, and High Contrast replaces every
    /// design: its system colours, with no depth, glow or accent bar and Soft's corners. It is decided once, as
    /// the window opens, from the same read of the settings file as the theme (Theme.Stored), and a change of
    /// it reopens the window as a change of theme does.
    internal static class Design
    {
        /// The Design preference the window opened with; set once, by Program.Main.
        internal static string Opened = Brand.DesignDefault;

        /// A stored Design as the settings layer reads it: one of Brand's designs exactly, and "soft" for
        /// anything else (Brand.DesignOf) - v0.6.10's "still" too, whose Reduce motion the settings layer adds
        /// (settings._migrate) and the window reads beside it in the same parse (Theme.Stored).
        internal static string Preference(object value)
        {
            return Brand.DesignOf(value);
        }

        /// The design a window draws in `theme` ("light", "dark" or "contrast") when `design` is chosen: the
        /// choice, and in High Contrast none but Soft's, which High Contrast has replaced. What a reopen compares,
        /// so a change of design under High Contrast, which draws nothing differently, reopens nothing. Pure.
        internal static string Drawn(string theme, string design)
        {
            return theme == Theme.Contrast ? Brand.DesignDefault : Preference(design);
        }
    }

    /// The brand colours of the theme and design in effect - Soft's, or since v0.6.10 a design's own - never a
    /// system colour. What High Contrast replaces is Palette's business; a few rules that name
    /// the High Contrast colour themselves (the scroll bar's) read the brand half here. Every colour is the one
    /// Brand.LookOf answers for the design and the theme: choosing a design's colours by its name is generated code
    /// (Brand.Look), and nothing here or anywhere else in the window names a design.
    internal static class Tokens
    {
        internal static bool Dark;
        /// The design whose colours these are (Brand.DesignColours): a design's own where it has them, and Soft's
        /// otherwise. Palette sets the design it draws in before it adopts a theme, and Adopt narrows it to this.
        internal static string Design = Brand.DesignDefault;
        /// The design and theme in effect, as Brand.LookOf answers them: the colours below and the check box's.
        internal static Brand.Look Look;
        internal static Color Ink, Muted, Line, Surface, Canvas, Raised, Inset, Accent, AccentHover, AccentPressed,
                              OnAccent, AccentSoft, Focus, Active, Idle, Attention, Success, Waiting, Warning, Danger,
                              Paused, Card, ShadowDark, ShadowLight;

        static Tokens()
        {
            Adopt(false);
        }

        internal static void Adopt(bool dark)
        {
            Dark = dark;
            Look = Brand.LookOf(Design, dark);
            Design = Look.Colours;
            Ink = Look.Ink; Muted = Look.Muted; Line = Look.Line; Surface = Look.Surface; Canvas = Look.Canvas;
            Raised = Look.Raised; Inset = Look.Inset; Accent = Look.Accent; AccentHover = Look.AccentHover;
            AccentPressed = Look.AccentPressed; OnAccent = Look.OnAccent; AccentSoft = Look.AccentSoft;
            Focus = Look.Focus; Active = Look.Active; Idle = Look.Idle; Attention = Look.Attention;
            Success = Look.Success; Waiting = Look.Waiting; Warning = Look.Warning; Danger = Look.Danger;
            Paused = Look.Paused; Card = Look.CardGround; ShadowDark = Look.ShadowDark; ShadowLight = Look.ShadowLight;
        }

        /// The check box's fill in the design and theme in effect (brand.check_box): its own colours' rule, so an
        /// unchecked box is the design's well colour and a disabled one its surface.
        internal static Color CheckFill(bool on, bool enabled)
        {
            return Look.CheckFill(on, enabled);
        }

        /// The check box's hairline edge in the design and theme in effect.
        internal static Color CheckEdge(bool on, bool enabled)
        {
            return Look.CheckEdge(on, enabled);
        }

        /// The check mark's colour in the design and theme in effect, or false when the box has no mark.
        internal static bool CheckMark(bool on, bool enabled, out Color mark)
        {
            return Look.CheckMark(on, enabled, out mark);
        }
    }

    /// The palette as the window uses it, with High Contrast honoured in one place. Light and Soft until the
    /// window adopts its design and theme (AdoptDesign, Adopt), which Program.Main does before the first control
    /// is made.
    ///
    /// v0.6.10: Contrast meant two things until the designs came - draw in system colours, and draw no depth,
    /// glow or tint - and Classic and Plain need the second without the first. So Contrast now means the system
    /// colours alone, and what a design may take away has a flag of its own that High Contrast also clears:
    /// Depth (shadows, wells, a lifted card), Halo (the status light's glow) and AccentBar (Classic's bar and
    /// underlined tab), with the corners' radii beside them. None of them changes a size, a margin or where
    /// anything is: a design changes paint, never layout.
    internal static class Palette
    {
        /// "light", "dark" or "contrast".
        internal static string Theme = AntigravityAutoResume.Theme.Light;
        internal static bool Contrast;
        /// The design the window is drawn in, one of Brand's designs as Brand.DesignOf reads it (AdoptDesign).
        internal static string Design = Brand.DesignDefault;
        /// The design in the theme in effect, as Brand.LookOf answers it: what the flags below are read from.
        internal static Brand.Look Look;
        /// Whether shadows, wells and a card's lift are drawn: the design has depth, and not High Contrast.
        internal static bool Depth;
        /// Whether the status light's glow is drawn: the design has one, and not High Contrast.
        internal static bool Halo;
        /// Whether Classic's accent bar and underlined tab are drawn: the design has them, and not High Contrast.
        internal static bool AccentBar;
        /// The corners, in CSS px: the design's (Brand.DesignRadius), never rounder than Soft's, and Soft's in High
        /// Contrast. Paint only.
        internal static int RadiusCard, RadiusControl, RadiusSmall, RadiusCheck;
        internal static Color Ink, Muted, Secondary, Line, Surface, Canvas, Raised, Inset, Accent, AccentHover,
                              AccentPressed, OnAccent, AccentSoft, Focus, Active, Idle, Attention, Success, Waiting,
                              Warning, Danger, Paused;
        /// A card's own ground: the surface in light, the surface lifted a step toward raised in dark.
        internal static Color Card;

        static Palette()
        {
            Adopt(AntigravityAutoResume.Theme.ContrastOn() ? AntigravityAutoResume.Theme.Contrast : AntigravityAutoResume.Theme.Light);
        }

        /// Draws everything from here on in `design` (one of Brand's four; anything else is Soft, as the settings
        /// layer reads it) and in the theme in effect again.
        internal static void AdoptDesign(string design)
        {
            Design = Brand.DesignOf(design);
            Adopt(Theme);
        }

        /// Draws everything from here on in `theme`: "light", "dark" or "contrast". Anything else is light. In
        /// the design in effect (AdoptDesign).
        internal static void Adopt(string theme)
        {
            Contrast = theme == AntigravityAutoResume.Theme.Contrast;
            bool dark = theme == AntigravityAutoResume.Theme.Dark;
            Theme = Contrast ? AntigravityAutoResume.Theme.Contrast : dark ? AntigravityAutoResume.Theme.Dark : AntigravityAutoResume.Theme.Light;
            Tokens.Design = Design;
            Tokens.Adopt(dark);
            Elevation.Forget();
            Look = Brand.LookOf(Design, dark);
            Depth = !Contrast && Look.Depth;
            Halo = !Contrast && Look.Glow;
            AccentBar = !Contrast && Look.AccentBar;
            Brand.Look corners = Brand.LookOf(AntigravityAutoResume.Design.Drawn(Theme, Design), dark);
            RadiusCard = corners.RadiusCard;
            RadiusControl = corners.RadiusControl;
            RadiusSmall = corners.RadiusSmall;
            RadiusCheck = corners.RadiusCheck;
            Ink           = Contrast ? SystemColors.WindowText : Tokens.Ink;
            Muted         = Contrast ? SystemColors.GrayText : Tokens.Muted;
            Secondary     = Contrast ? SystemColors.WindowText : Tokens.Muted;
            Line          = Contrast ? SystemColors.WindowFrame : Tokens.Line;
            Surface       = Contrast ? SystemColors.Window : Tokens.Surface;
            Card          = Contrast ? SystemColors.Window : Tokens.Card;
            Canvas        = Contrast ? SystemColors.Control : Tokens.Canvas;
            Raised        = Contrast ? SystemColors.Window : Tokens.Raised;
            Inset         = Contrast ? SystemColors.Window : Tokens.Inset;
            Accent        = Contrast ? SystemColors.Highlight : Tokens.Accent;
            AccentHover   = Contrast ? SystemColors.Highlight : Tokens.AccentHover;
            AccentPressed = Contrast ? SystemColors.Highlight : Tokens.AccentPressed;
            OnAccent      = Contrast ? SystemColors.HighlightText : Tokens.OnAccent;
            AccentSoft    = Contrast ? SystemColors.Highlight : Tokens.AccentSoft;
            Focus         = Contrast ? SystemColors.WindowText : Tokens.Focus;
            Active        = Contrast ? SystemColors.Highlight : Tokens.Active;
            Idle          = Contrast ? SystemColors.GrayText : Tokens.Idle;
            Attention     = Contrast ? SystemColors.WindowText : Tokens.Attention;
            Success       = Contrast ? SystemColors.WindowText : Tokens.Success;
            Waiting       = Contrast ? SystemColors.WindowText : Tokens.Waiting;
            Warning       = Contrast ? SystemColors.WindowText : Tokens.Warning;
            Danger        = Contrast ? SystemColors.WindowText : Tokens.Danger;
            Paused        = Contrast ? SystemColors.GrayText : Tokens.Paused;
        }

        /// Whether the window is drawn dark: the dark theme, and not High Contrast.
        internal static bool Dark
        {
            get { return Tokens.Dark && !Contrast; }
        }
    }

    /// Drawing helpers shared by every soft control.
    internal static class Soft
    {
        [DllImport("user32.dll")]
        private static extern bool SystemParametersInfo(int action, int param, ref bool value, int winIni);

        [DllImport("user32.dll")]
        private static extern int GetWindowLong(IntPtr window, int index);

        private const int SPI_GETCLIENTAREAANIMATION = 0x1042;
        private const int GWL_STYLE = -16;
        private const int WS_VISIBLE = 0x10000000;

        /// This product's own "Reduce motion" setting: read from the settings file as the window opens
        /// (Theme.Stored, Program.Main), and adopted again when the bridge's settings read comes back.
        internal static bool ReduceMotionSetting;

        /// The moment of its breath every status light is held at, in milliseconds, or -1 for the
        /// light's own clock - which is what anybody running the product gets.
        ///
        /// A picture of a light that breathes is taken at whatever moment the capture happened to
        /// fall on, so the same window photographed twice came out with the dot at two different
        /// brightnesses and every screenshot in the repository changed for a reason that was not
        /// the source. ANTIGRAVITY_AR_STILL_LIGHT=&lt;ms&gt; holds the breath still at that moment;
        /// build/capture_window.ps1 sets it to 0, where the breath is brightest. Read once, at
        /// start, and never set by the product itself - only by the render mode, which draws each
        /// frame of a motion picture at its own moment (WindowRender.cs).
        internal static double StillLightMs = ReadStillLight();

        /// The moment the window is to believe it is, in seconds since 1970, or -1 for the real
        /// clock - which is what anybody running the product gets.
        ///
        /// The window works out a countdown itself, from the times in an answer against now, so a
        /// picture of the same pinned records taken a minute later showed one minute less and the
        /// screenshot changed for a reason that was not the source. ANTIGRAVITY_AR_STILL_NOW=&lt;epoch&gt;
        /// makes the window read that moment instead; build/make_screenshots.py sets it to the
        /// moment its records are seeded at. Read once, at start, and never set by the product.
        internal static readonly double StillNow = ReadStillNow();

        /// The moment a picture shows StillNow as on the clock, in seconds since 1970, or -1 - which is
        /// what anybody running the product gets.
        ///
        /// The bridge behind the window runs on the real clock, so the records a picture is of are seeded
        /// at the real moment it is taken, and History printed that day's dates and times: every picture
        /// of it changed whenever it was made again, for a reason that was not the source.
        /// ANTIGRAVITY_AR_STILL_CLOCK=&lt;epoch&gt; makes every date and time of day the window prints (When,
        /// ClockTime) read as if StillNow were that moment, in UTC, as the notification card prints its
        /// reset: moved by as much, so they stay as far apart as they were, and the same whichever day,
        /// and in whichever zone, a picture is taken. build/make_screenshots.py sets it to the panel's and
        /// the popup's moment. Only with StillNow; read once, at start, and never set by the product.
        internal static readonly double StillClock = StillNow > 0 ? ReadMoment("ANTIGRAVITY_AR_STILL_CLOCK") : -1;

        /// The name of an event to set once the page the window opened on is drawn from the bridge's
        /// answers and holds still (SettingsForm.WatchForStill), or null - which is what anybody running
        /// the product gets.
        ///
        /// Nothing said when a window was ready to be photographed, so every picture was taken a fixed
        /// fifteen seconds after its window started, whatever the window was doing by then: about
        /// twenty-five pictures, one after another, spent six minutes waiting. ANTIGRAVITY_AR_STILL_READY=&lt;name&gt;
        /// makes the window say so; build/capture_window.ps1 creates the event, sets this, and waits for
        /// it with the old wait as its limit. Read once, at start, and never set by the product.
        internal static readonly string StillReady = ReadStillReady();

        private static string ReadStillReady()
        {
            try
            {
                string set = Environment.GetEnvironmentVariable("ANTIGRAVITY_AR_STILL_READY");
                if (!string.IsNullOrEmpty(set) && set.Length <= 200) return set;
            }
            catch (Exception) { }
            return null;
        }

        private static double ReadStillNow()
        {
            return ReadMoment("ANTIGRAVITY_AR_STILL_NOW");
        }

        /// A moment a picture names in the variable `name`, in seconds since 1970, or -1 where it names none.
        private static double ReadMoment(string name)
        {
            try
            {
                double seconds;
                string set = Environment.GetEnvironmentVariable(name);
                if (!string.IsNullOrEmpty(set) &&
                    double.TryParse(set, System.Globalization.NumberStyles.Float,
                                    System.Globalization.CultureInfo.InvariantCulture, out seconds) &&
                    seconds > 0) return seconds;
            }
            catch (Exception) { }
            return -1;
        }

        private static double ReadStillLight()
        {
            try
            {
                double ms;
                string set = Environment.GetEnvironmentVariable("ANTIGRAVITY_AR_STILL_LIGHT");
                if (!string.IsNullOrEmpty(set) &&
                    double.TryParse(set, System.Globalization.NumberStyles.Float,
                                    System.Globalization.CultureInfo.InvariantCulture, out ms) &&
                    ms >= 0 && ms < 1000000) return ms;
            }
            catch (Exception) { }
            return -1;
        }

        /// Windows' "Animation effects" switch as ReduceMotion reads it: Windows, asked each time
        /// (WindowsAnimationEffects). The window never sets it. It is the one input a probe stands its own
        /// answer in, so motion is tested alike on every machine - GitHub's Windows runner has the switch
        /// off, and there every glide was immediate and the tests of the glide failed or were skipped -
        /// and never by changing Windows' own setting. Null reads as a Windows that could not be asked.
        internal static Func<bool> WindowsAnimates = WindowsAnimationEffects;

        /// Windows' "Animation effects" switch (SPI_GETCLIENTAREAANIMATION), asked now: true while it is on,
        /// and when Windows cannot be asked.
        internal static bool WindowsAnimationEffects()
        {
            try
            {
                bool animate = true;
                if (SystemParametersInfo(SPI_GETCLIENTAREAANIMATION, 0, ref animate, 0)) return animate;
            }
            catch (Exception) { }
            return true;
        }

        /// Whether anything may move. Windows' "Animation effects" switch, this product's own
        /// setting, and High Contrast each turn motion off; nothing turns it back on.
        internal static bool ReduceMotion
        {
            get
            {
                if (ReduceMotionSetting || Palette.Contrast) return true;
                Func<bool> animates = WindowsAnimates;
                try
                {
                    return animates != null && !animates();
                }
                catch (Exception) { }
                return false;
            }
        }

        internal static int Px(int atNinetySix)
        {
            return (int)Math.Round(atNinetySix * SettingsForm.DpiScale);
        }

        internal static float PxF(double atNinetySix)
        {
            return (float)(atNinetySix * SettingsForm.DpiScale);
        }

        /// A 1px hairline in device pixels: whole pixels only, as the panel's border is drawn, so it
        /// stays crisp - one pixel up to 199%, two at 200%.
        internal static int Hairline
        {
            get { return Math.Max(1, (int)Math.Floor(SettingsForm.DpiScale + 1e-6)); }
        }

        /// Whether a control is shown as far as its own window goes, whatever its parents are.
        /// `Visible` answers false for everything inside a window that has not been shown yet,
        /// which would leave a capture of that window without a single shadow.
        internal static bool Shown(Control control)
        {
            if (!control.IsHandleCreated) return control.Visible;
            return (GetWindowLong(control.Handle, GWL_STYLE) & WS_VISIBLE) != 0;
        }

        private static readonly System.Reflection.MethodInfo OwnState =
            typeof(Control).GetMethod("GetState", System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Instance);

        // The same method, bound once as a delegate. It is asked on a dozen hot paths - every layout of
        // every row, card and page - and `MethodInfo.Invoke` boxes an argument array and walks the
        // reflection layer each time, which is about a microsecond a call for an answer that is a bit
        // test. Binding is done once, and falls back to the reflection call if it cannot be done at all.
        private delegate bool StateOf(Control control, int bit);

        private static readonly StateOf OwnStateCall = BindOwnState();

        private static StateOf BindOwnState()
        {
            if (OwnState == null) return null;
            try { return (StateOf)Delegate.CreateDelegate(typeof(StateOf), OwnState); }
            catch (Exception) { return null; }
        }

        /// Whether a control was told to be visible, which is whether layout makes room for it -
        /// whatever its parents are, and with or without a window.
        internal static bool OwnVisible(Control control)
        {
            if (OwnStateCall != null) return OwnStateCall(control, 2);
            return OwnState == null ? control.Visible : (bool)OwnState.Invoke(control, new object[] { 2 });
        }

        /// Hands a turn of the wheel that `control` would not use to the nearest page around it that
        /// can still scroll that way. True when one did.
        internal static bool PassWheel(Control control, int delta)
        {
            for (Control c = control == null ? null : control.Parent; c != null; c = c.Parent)
            {
                var page = c as SoftPage;
                if (page != null && page.Wheel(delta)) return true;
            }
            return false;
        }

        /// Whether two colours are the same to look at: within a step of each other on every channel.
        /// The tokens a ground can be are far further apart than this, so it names one without matching
        /// a literal.
        internal static bool Near(Color one, Color other)
        {
            return Math.Abs(one.R - other.R) <= 2 && Math.Abs(one.G - other.G) <= 2
                   && Math.Abs(one.B - other.B) <= 2;
        }

        internal static Color Mix(Color from, Color to, double amount)
        {
            amount = Math.Max(0, Math.Min(1, amount));
            return Color.FromArgb(
                (int)Math.Round(from.R + (to.R - from.R) * amount),
                (int)Math.Round(from.G + (to.G - from.G) * amount),
                (int)Math.Round(from.B + (to.B - from.B) * amount));
        }

        internal static Color WithAlpha(Color colour, double opacity)
        {
            return Color.FromArgb((int)Math.Round(255 * Math.Max(0, Math.Min(1, opacity))), colour);
        }

        /// v0.6.24: every rounded body's outline - Figma's squircle at the design's smoothing (Shape.Smoothing), and
        /// in Classic and Plain, or where the budget leaves a corner circular (a pill), the arcs it always drew.
        internal static GraphicsPath Rounded(RectangleF bounds, float radius)
        {
            return Shape.Squircle(bounds, radius, Shape.Smoothing);
        }

        /// A body filling `face`: the fill, then the hairline inside its edge - the panel's
        /// `background` and `border: 1px solid`. The caller has already painted what lies
        /// behind the corners, and any inset shadow goes between the two (`inset`).
        internal static void Body(Graphics g, Rectangle face, float radius, Color fill, Color edge, bool inset)
        {
            Body(g, face, radius, fill, edge, inset ? "inset" : null);
        }

        /// The same, with the inset shadows of the elevation recipe `inner` between the fill and the
        /// hairline: a well's ("inset"), or in dark a card's one-pixel top light ("card"). Null for none.
        internal static void Body(Graphics g, Rectangle face, float radius, Color fill, Color edge, string inner)
        {
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            using (var path = Rounded(face, radius))
            using (var brush = new SolidBrush(fill))
                g.FillPath(brush, path);
            int hairline = Hairline;
            if (inner != null)
                Elevation.StampInner(g, Rectangle.Inflate(face, -hairline, -hairline), inner, radius - hairline, face);
            Edge(g, face, radius, edge, hairline);
            g.Restore(state);
        }

        [DllImport("dwmapi.dll")]
        private static extern int DwmSetWindowAttribute(IntPtr window, int attribute, ref int value, int size);

        [DllImport("uxtheme.dll", CharSet = CharSet.Unicode)]
        private static extern int SetWindowTheme(IntPtr window, string application, string idList);

        // DWMWA_USE_IMMERSIVE_DARK_MODE: 20 from Windows 10 20H1, 19 on the builds before it.
        internal const int DarkTitleBarAttribute = 20;
        internal const int DarkTitleBarAttributeBefore20H1 = 19;

        // DWMWA_WINDOW_CORNER_PREFERENCE and DWMWCP_ROUND (Windows 11): the corners Windows rounds a window with.
        internal const int CornerPreferenceAttribute = 33, CornerRound = 2;

        /// A top-level window's frame as Windows draws it round a window whose caption is ours (v0.6.24, gui/SoftChrome.cs):
        /// asked for round corners in every theme - a window with no caption strip may otherwise lose them (Windows 11; a
        /// Windows that knows no such attribute keeps its square ones) - and in the dark theme Windows' dark border, as it
        /// draws its own dark apps'. A Windows that knows neither dark attribute keeps its light border.
        internal static void TitleBar(Form form)
        {
            // v0.6.20: and mirrored when the window being built is (Mirror.Window) - every window and dialog calls this.
            Mirror.Apply(form);
            if (form != null)
            {
                EventHandler round = delegate
                {
                    // v0.6.24 W5: a window with a corner of its own asks DWM for what that corner needs (WindowCorner.Prefer).
                    WindowCorner own = WindowCorner.Of(form);
                    if (own != null)
                    {
                        own.Prefer();
                        return;
                    }
                    int corner = CornerRound;
                    try { DwmSetWindowAttribute(form.Handle, CornerPreferenceAttribute, ref corner, 4); }
                    catch (Exception) { /* no dwmapi, or no such attribute: Windows' own corners */ }
                };
                form.HandleCreated += round;
                if (form.IsHandleCreated) round(form, EventArgs.Empty);
            }
            if (!Palette.Dark || form == null) return;
            EventHandler apply = delegate
            {
                int on = 1;
                try
                {
                    if (DwmSetWindowAttribute(form.Handle, DarkTitleBarAttribute, ref on, 4) != 0)
                        DwmSetWindowAttribute(form.Handle, DarkTitleBarAttributeBefore20H1, ref on, 4);
                }
                catch (Exception) { /* no dwmapi, or no such attribute: the title bar stays light */ }
            };
            form.HandleCreated += apply;
            if (form.IsHandleCreated) apply(form, EventArgs.Empty);
        }

        /// A dialog's title bar: Soft.TitleBar's, and no icon in it (the owner, 2026-11-01: a window the Dashboard opens inside
        /// itself is better with none; its own main window, the tray icon and the popup keep theirs). Every dialog the window
        /// builds calls this and not Soft.TitleBar, so one that is added has no icon without asking; a dialog is never in the
        /// taskbar (ShowInTaskbar = false), so there is no button to give an icon either. tests/test_gui_dialog_icons.py.
        /// v0.6.24: and the caption is the dialog's own - a title row on its ground at its top with its title and the
        /// caption buttons (SoftDialog, made as the dialog is), Windows' title bar gone.
        internal static void DialogBar(Form dialog)
        {
            if (dialog != null) dialog.ShowIcon = false;
            var soft = dialog as SoftDialog;
            if (soft != null) soft.Titled = true;
            TitleBar(dialog);
        }

        /// The scroll bars Windows draws on a native control - a text box's - in its dark style, in the
        /// dark theme only. Best effort: an older Windows keeps its light ones.
        internal static void NativeScrollBars(Control control)
        {
            if (!Palette.Dark || control == null) return;
            EventHandler apply = delegate
            {
                try { SetWindowTheme(control.Handle, "DarkMode_Explorer", null); }
                catch (Exception) { }
            };
            control.HandleCreated += apply;
            if (control.IsHandleCreated) apply(control, EventArgs.Empty);
        }

        /// A line `width` device pixels wide, just inside the edge of a body filling `face`.
        internal static void Edge(Graphics g, Rectangle face, float radius, Color colour, float width)
        {
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            var inner = new RectangleF(face.X + width / 2f, face.Y + width / 2f, face.Width - width, face.Height - width);
            using (var path = Rounded(inner, Math.Max(0f, radius - width / 2f)))
            using (var pen = new Pen(colour, width))
                g.DrawPath(pen, path);
            g.Restore(state);
        }

        /// A shallow well a value sits in: the inset fill, the inset shadow, the hairline, or a
        /// two-pixel focus line inside the edge while it has the keyboard. The panel draws its
        /// focus outline outside the field; a child window cannot, so it goes inside.
        internal static void InsetWell(Graphics g, Rectangle face, float radius, bool focused)
        {
            Body(g, face, radius, Palette.Inset, Palette.Line, Palette.Depth);
            if (focused) Edge(g, face, radius, Palette.Focus, PxF(Brand.FocusWidth));
        }

        /// The well with its focus line `focus` of the way in (v0.6.23): 0 none, 1 exactly InsetWell's.
        internal static void InsetWellAt(Graphics g, Rectangle face, float radius, double focus)
        {
            Body(g, face, radius, Palette.Inset, Palette.Line, Palette.Depth);
            if (focus > 0.0) Edge(g, face, radius, focus >= 1.0 ? Palette.Focus : WithAlpha(Palette.Focus, focus), PxF(Brand.FocusWidth));
        }

        /// The well at a position that need not be whole pixels, for a page that draws one
        /// inside a cell rather than as a control.
        internal static void Well(Graphics g, RectangleF body, float radius, bool focused)
        {
            InsetWell(g, Rectangle.Round(body), radius, focused);
        }

        /// The switch every true-or-false setting is drawn as: a 40 by 22 pill, a well with a
        /// grey knob at the left when off, the accent with a white knob at the right when on.
        /// Disabled, the track and knob fade halfway into `ground`; the words beside it say
        /// the rest. In a design without depth (Classic, Plain) the well is flat: its fill and its
        /// hairline, with the same flat knob.
        internal static void Switch(Graphics g, Rectangle track, bool on, bool enabled, Color ground)
        {
            SwitchAt(g, track, on ? 1.0 : 0.0, enabled, ground);
        }

        /// The switch `on` of the way from off (0) to on (1), as it glides between them (v0.6.5): the
        /// knob that far along its travel and between its two colours, and the accent laid over the
        /// well at that opacity, so the track cross-fades from the grey well to the accent. At 0 and 1
        /// it is exactly the switch at rest.
        internal static void SwitchAt(Graphics g, Rectangle track, double on, bool enabled, Color ground)
        {
            SwitchSide(g, track, on, enabled, ground, false);
        }

        /// The same, `mirrored` in a window written right to left (v0.6.20, Mirror): the knob at the right when off and
        /// travelling left to on, as the popup's and the panel's switch do. A name of its own, not a second SwitchAt:
        /// the tests reach SwitchAt by its name alone.
        internal static void SwitchSide(Graphics g, Rectangle track, double on, bool enabled, Color ground, bool mirrored)
        {
            SwitchLive(g, track, on, enabled ? 1.0 : 0.0, 0.0, 0.0, ground, mirrored);
        }

        /// How much wider than round the knob is while the switch is held down: the switch's own tell that it is being pressed.
        internal const double KnobPressed = 0.25;

        /// The switch with the three things that move besides its travel (v0.6.23), each from 0 to 1 and exact at its ends:
        /// `live`, how enabled it is (0 fades it halfway into `ground`, as a disabled switch is); `hover`, the pointer on it
        /// (the well comes up to the surface, the accent brightens a step, the panel's :hover); `press`, held down (the knob
        /// widens toward where it would travel). At live 1, hover 0 and press 0 it is the switch SwitchSide always drew.
        internal static void SwitchLive(Graphics g, Rectangle track, double on, double live, double hover, double press, Color ground, bool mirrored)
        {
            on = Math.Max(0.0, Math.Min(1.0, on));
            live = Math.Max(0.0, Math.Min(1.0, live));
            float radius = track.Height / 2f;
            Color offFill = Palette.Inset, offEdge = Palette.Line, onFill = Palette.Accent, onEdge = Palette.Accent;
            Color offKnob = Palette.Contrast ? SystemColors.WindowText : Palette.Muted, onKnob = Palette.OnAccent;
            if (hover > 0.0 && !Palette.Contrast)
            {
                offFill = Mix(offFill, Palette.Surface, hover);
                onFill = Mix(onFill, Palette.AccentHover, hover);
                onEdge = Mix(onEdge, Palette.AccentHover, hover);
            }
            if (live < 1.0 && !Palette.Contrast)
            {
                double fade = 0.5 * (1.0 - live);
                offFill = Mix(offFill, ground, fade);
                offEdge = Mix(offEdge, ground, fade);
                offKnob = Mix(offKnob, ground, fade);
                onFill = Mix(onFill, ground, fade);
                onEdge = Mix(onEdge, ground, fade);
                onKnob = Mix(onKnob, ground, fade);
            }
            if (on >= 1.0) Body(g, track, radius, onFill, onEdge, false);
            else
            {
                Body(g, track, radius, offFill, offEdge, live >= 1.0 && Palette.Depth);
                if (on > 0.0)
                {
                    GraphicsState faded = g.Save();
                    g.SmoothingMode = SmoothingMode.AntiAlias;
                    g.PixelOffsetMode = PixelOffsetMode.Half;
                    using (var path = Rounded(track, radius))
                    using (var brush = new SolidBrush(WithAlpha(onFill, on)))
                        g.FillPath(brush, path);
                    g.Restore(faded);
                    Edge(g, track, radius, WithAlpha(onEdge, on), Hairline);
                }
            }
            float size = PxF(Brand.Knob), inset = PxF(Brand.KnobInset);
            press = Math.Max(0.0, Math.Min(1.0, press));
            // Held, the knob grows toward the way it would go: from the off end rightward, from the on end leftward.
            float wider = (float)(size * KnobPressed * press);
            float width = size + wider;
            float x = track.X + inset + (float)(PxF(Brand.KnobTravel) * on) - (float)(wider * on);
            if (mirrored) x = track.X + track.Right - x - width;
            Color knob = on <= 0.0 ? offKnob : on >= 1.0 ? onKnob : Mix(offKnob, onKnob, on);
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            using (var brush = new SolidBrush(knob))
            {
                float top = track.Y + (track.Height - size) / 2f;
                if (press <= 0.0) g.FillEllipse(brush, x, top, size, size);
                else
                    using (GraphicsPath pill = Rounded(new RectangleF(x, top, width, size), size / 2f))
                        g.FillPath(brush, pill);
            }
            g.Restore(state);
        }

        /// Draws `image` over `dest` at `opacity`, for a part fading in over what is already there.
        internal static void Faded(Graphics g, Image image, Rectangle dest, double opacity)
        {
            if (opacity <= 0.0) return;
            if (opacity >= 1.0)
            {
                g.DrawImage(image, dest, 0, 0, image.Width, image.Height, GraphicsUnit.Pixel);
                return;
            }
            var matrix = new ColorMatrix();
            matrix.Matrix33 = (float)opacity;
            using (var attributes = new ImageAttributes())
            {
                attributes.SetColorMatrix(matrix);
                g.DrawImage(image, dest, 0, 0, image.Width, image.Height, GraphicsUnit.Pixel, attributes);
            }
        }

        /// The keyboard focus ring as the panel draws it: two pixels wide, two pixels out from
        /// the face, its corners following the face's.
        internal static void Ring(Graphics g, Rectangle face, float radius)
        {
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            float width = PxF(Brand.FocusWidth), middle = PxF(Brand.FocusOffset) + width / 2f;
            var ring = new RectangleF(face.X - middle, face.Y - middle, face.Width + middle * 2f, face.Height + middle * 2f);
            using (var path = Rounded(ring, radius + middle))
            using (var pen = new Pen(Palette.Focus, width))
                g.DrawPath(pen, path);
            g.Restore(state);
        }

        /// The older ring, drawn inside a control that insets its own body.
        internal static void FocusRing(Graphics g, RectangleF around, float radius)
        {
            g.SmoothingMode = SmoothingMode.AntiAlias;
            float gap = PxF(2);
            var ring = new RectangleF(around.X - gap, around.Y - gap, around.Width + gap * 2, around.Height + gap * 2);
            using (var path = Rounded(ring, radius + gap))
            using (var pen = new Pen(Palette.Focus, PxF(2)))
                g.DrawPath(pen, path);
        }

        // ------------------------------------------------------------------ type

        private static Font baseFont;
        private static readonly Dictionary<string, Font> fonts = new Dictionary<string, Font>();

        /// The font every role is a variant of: the window's, which is Windows' message font.
        /// Settable so a measurement can stand in another scale's or another system's font.
        internal static Font BaseFont
        {
            get
            {
                if (baseFont == null) baseFont = SystemFonts.MessageBoxFont;
                return baseFont;
            }
            set
            {
                // The old fonts are not disposed: a control may still be drawing with one.
                baseFont = value;
                fonts.Clear();
            }
        }

        /// A font for a role in the panel's type table, at the size the window has always used
        /// for it - only the weight follows the panel. Cached: a page switch used to create two
        /// fonts every time, and a cached font must never be disposed by whoever asked for it.
        ///
        /// body, help, count: the window's font. label, button, chip, nav: the same (500, which
        /// is Regular). heading, name, nav_current: 600. title: 1.5pt larger, 600 (card
        /// headings). display: 2.5pt larger, 600 (the header). figure: 3pt larger, 600 (the
        /// Overview's count of what is waiting). Points as Windows draws them on a monitor of the window's own scale: at
        /// FontFactor (v0.6.20), as the window's font already is (SettingsForm.AtDisplayScale) - a window drawn at 150 %
        /// where Windows turns points into pixels at 200 % had its headings 1.5 pt of 200 % larger where they are 1.5 pt
        /// of 150 % on a 150 % monitor. Nothing changes where the factor is 1.
        internal static Font RoleFont(string role)
        {
            Font font;
            string key = role ?? "body";
            if (fonts.TryGetValue(key, out font)) return font;
            float larger = (key == "display" ? 2.5f : key == "title" ? 1.5f : key == "figure" ? 3f : 0f) * SettingsForm.FontFactor;
            int weight = key == "heading" || key == "name" || key == "nav_current" || key == "title" ||
                         key == "display" || key == "figure" ? 600
                       : key == "label" || key == "button" || key == "chip" || key == "nav" ? 500 : 400;
            font = Weighted(BaseFont, BaseFont.SizeInPoints + larger, weight);
            fonts[key] = font;
            return font;
        }

        /// The edition after the version, quiet secondary text (VersionLabel; the owner's decision of 2026-10-02):
        /// AsideShare of the version's size, but never under AsideLeast. The mock he approved then, after asking twice
        /// for it smaller, set 10 px beside a 16 px version; on 2026-10-15 he asked for it smaller again ("글씨 크기 더
        /// 줄였음 좋겠어"), so it is one pixel down: 9 px beside 16, and never under those 9 px at 96 DPI (6.75 pt) - at
        /// the window's usual 9 pt the share alone would be 5 pt, too small to read, and from Windows' text size 150%
        /// up the share is what sets it. Never larger than the version. The panel's heading takes the same two numbers
        /// (panel.css, .edition).
        internal const float AsideShare = 0.5625f;
        internal const float AsideLeast = 6.75f;

        internal static float AsidePoints(float version)
        {
            // The least at FontFactor, as RoleFont's steps are: 6.75 pt where Windows' points are the window's own.
            return Math.Min(version, Math.Max(AsideLeast * SettingsForm.FontFactor, version * AsideShare));
        }

        /// A CSS weight in GDI. 400 and 500 are Regular: Malgun Gothic and the CJK UI faces have
        /// no medium, and a medium Segoe UI would run wider than every label was measured at.
        /// 600 is the face's own semibold where it has one ("Segoe UI" and its variants), and
        /// Bold otherwise.
        internal static Font Weighted(Font from, float points, int weight)
        {
            if (weight < 600) return new Font(from.FontFamily, points, FontStyle.Regular, GraphicsUnit.Point);
            string family = from.FontFamily.Name;
            if (family.StartsWith("Segoe UI", StringComparison.Ordinal) && !family.EndsWith("Semibold", StringComparison.Ordinal))
            {
                try
                {
                    using (var semibold = new FontFamily(family + " Semibold"))
                        return new Font(semibold.Name, points, FontStyle.Regular, GraphicsUnit.Point);
                }
                catch (ArgumentException) { /* not installed: Bold, below */ }
            }
            return new Font(from.FontFamily, points, FontStyle.Bold, GraphicsUnit.Point);
        }

        // ------------------------------------------------------------------ chips

        /// The tinted ground a state word sits on: the state's colour, faint, over the surface.
        internal static Color Tint(Color tone, Color over)
        {
            return Palette.Contrast ? over : Mix(over, tone, 0.12);
        }

        internal static Size ChipSize(string text, Font font)
        {
            Size measured = TextRenderer.MeasureText(text ?? "", font, new Size(int.MaxValue, int.MaxValue),
                                                     TextFormatFlags.SingleLine | TextFormatFlags.NoPadding);
            return new Size(measured.Width + Px(Brand.ChipPadX * 2), measured.Height + Px(6));
        }

        /// A pill with a state word, in the chip role's font. Returns how wide it was drawn.
        internal static int Chip(Graphics g, Rectangle cell, string text, Color tone)
        {
            return Chip(g, cell, text, RoleFont("chip"), tone, Palette.Surface);
        }

        /// A pill with a state word: no border and no shadow, its ground the state's colour at
        /// 12% over the surface whatever it sits on, as the panel's chips are. In High Contrast
        /// the ground is `over`, the ground it sits on. Returns how wide it was drawn.
        internal static int Chip(Graphics g, Rectangle cell, string text, Font font, Color tone, Color over)
        {
            return Chip(g, cell, text, font, tone, over, false);
        }

        /// The same, at the cell's right and read right to left when `mirrored` (v0.6.20, Mirror).
        internal static int Chip(Graphics g, Rectangle cell, string text, Font font, Color tone, Color over, bool mirrored)
        {
            if (string.IsNullOrEmpty(text)) return 0;
            Size size = ChipSize(text, font);
            int width = Math.Min(size.Width, Math.Max(Px(Brand.CountMinWidth), cell.Width));
            var body = new RectangleF(mirrored ? cell.Right - width : cell.X,
                                      cell.Y + (float)Math.Floor((cell.Height - size.Height) / 2f), width, size.Height);
            GraphicsState state = g.Save();
            g.SmoothingMode = SmoothingMode.AntiAlias;
            g.PixelOffsetMode = PixelOffsetMode.Half;
            using (var path = Rounded(body, body.Height / 2f))
            using (var brush = new SolidBrush(Palette.Contrast ? over : Mix(Palette.Surface, tone, 0.12)))
                g.FillPath(brush, path);
            g.Restore(state);
            TextRenderer.DrawText(g, text, font, Rectangle.Round(body), tone,
                                  Mirror.Words(mirrored, TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter |
                                                         TextFormatFlags.SingleLine | TextFormatFlags.EndEllipsis |
                                                         TextFormatFlags.NoPadding));
            return width;
        }

        // ------------------------------------------------------------------ lines

        /// Whether `text` has Korean in it, whose words Windows' own wrapping splits (Wrap).
        internal static bool SplitsWords(string text)
        {
            if (string.IsNullOrEmpty(text)) return false;
            foreach (char c in text)
                if ((c >= '\uAC00' && c <= '\uD7AF') || (c >= '\u1100' && c <= '\u11FF') || (c >= '\u3130' && c <= '\u318F') ||
                    (c >= '\uA960' && c <= '\uA97F') || (c >= '\uD7B0' && c <= '\uD7FF'))
                    return true;
            return false;
        }

        /// Whether `text` drawn with `format` is broken into its lines here (Wrap) rather than by Windows: text with Korean
        /// in it (SplitsWords), and (v0.6.27) text read right to left or with letters of a language written right to left.
        /// Read right to left, Windows' own wrapping counts the space a line ends at, which left to right it lets hang past
        /// the edge: a line that fits within a space of the edge loses its last word to the next line (measured: Persian
        /// statement.goal_continuation.risks, a line of 535 px and its space of 3 at 537, one line more in the Advanced page's
        /// About card than the same words read left to right; and Arabic help.theme, 590 px wide unbounded and a line
        /// higher at 590). Broken here, a line ends where it fits without its space, whichever way it is read.
        internal static bool BreaksItself(string text, TextFormatFlags format)
        {
            if (string.IsNullOrEmpty(text)) return false;
            if (SplitsWords(text) || (format & TextFormatFlags.RightToLeft) != 0) return true;
            // Hebrew, Arabic and their presentation forms, as Mirror.Strong tells them: the same words break the same way
            // laid out in a window read left to right (the mirrored layout's comparison, SettingsForm.MirrorCompare).
            foreach (char c in text)
                if ((c >= '\u0590' && c <= '\u08FF') || (c >= '\uFB1D' && c <= '\uFDFF') || (c >= '\uFE70' && c <= '\uFEFE'))
                    return true;
            return false;
        }

        /// A character a line may end before or after: Chinese and Japanese are set without spaces - the ranges of
        /// tray_popup's _breaks_anywhere.
        private static bool BreaksAnywhere(char c)
        {
            return (c >= '\u2E80' && c <= '\u9FFF') || (c >= '\uF900' && c <= '\uFAFF') || (c >= '\uFF00' && c <= '\uFFEF');
        }

        private static bool Space(char c)
        {
            return c == ' ' || c == '\t' || c == '\u3000';
        }

        private static readonly Dictionary<string, string> wrapped = new Dictionary<string, string>();

        /// `text` broken into the lines it is drawn in, `width` wide in `font` as TextRenderer draws it with `format`
        /// (v0.6.5): a line ends at a space, and in a run of Chinese or Japanese between any two characters - never
        /// inside a Korean word. Windows' own wrapping breaks Korean between any two syllables, and was the only one
        /// of the three surfaces that split a word across two lines (the review found 'is locked or' cut
        /// after its first syllable in the notification card's help line); the popup breaks it at its
        /// spaces (tray_popup.unbroken) and the panel keeps its words whole (word-break: keep-all). So text with
        /// Korean in it comes back with a line break where each line ends, and Windows, given the same format and
        /// width, has nothing left to break; a word wider than the whole line is left on a line of its own, for
        /// Windows to break where it must, as the panel's overflow-wrap does. (v0.6.27) Text read right to left, or with
        /// letters of a language written right to left, is broken here too (BreaksItself): Windows' right-to-left wrapping
        /// counts the space a line ends at. A value embedded in it (Mirror.Embed) that a line ends inside is closed at the
        /// end of that line and opened again at the start of the next, as one paragraph's embedding would carry on.
        /// Anything else comes back as it is, and Windows breaks it as it always has - Chinese and Japanese between
        /// characters, as the popup does. Measure and draw what this returns, never the text itself, or the two disagree.
        internal static string Wrap(string text, Font font, int width, TextFormatFlags format)
        {
            if (!BreaksItself(text, format) || font == null || width <= 0 || width >= 1000000) return text;
            string key = width.ToString() + "|" + ((int)format).ToString() + "|" + font.Name + "|" +
                         font.SizeInPoints.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         ((int)font.Style).ToString() + "|" + text;
            string found;
            if (wrapped.TryGetValue(key, out found)) return found;
            // One line as Windows measures it before it wraps: the same prefix and padding, on one line.
            TextFormatFlags line = (format & (TextFormatFlags.NoPrefix | TextFormatFlags.HidePrefix | TextFormatFlags.PrefixOnly |
                                              TextFormatFlags.NoPadding | TextFormatFlags.LeftAndRightPadding |
                                              TextFormatFlags.RightToLeft)) | TextFormatFlags.SingleLine;
            var lines = new StringBuilder();
            string[] paragraphs = text.Replace("\r\n", "\n").Split('\n');
            for (int p = 0; p < paragraphs.Length; p++)
            {
                if (p > 0) lines.Append('\n');
                WrapParagraph(paragraphs[p], font, width, line, lines);
            }
            string result = lines.ToString();
            // 4096, from 512: the Korean catalog alone holds 567 strings that wrap, and a layout pass asks
            // for several widths of each, so the old ceiling emptied the cache during a single page and
            // every wipe re-ran the per-word measuring loop below.
            if (wrapped.Count > 4096) wrapped.Clear();
            wrapped[key] = result;
            return result;
        }

        private static readonly Dictionary<int, SolidBrush> brushes = new Dictionary<int, SolidBrush>();

        /// A brush of this colour, kept. Painting happens on one thread, and the window's lists drew two
        /// new brushes for every cell of every row on every repaint - two hundred and forty of them for
        /// one list - each allocated, used for one rectangle and thrown away. Never dispose what this
        /// returns: it belongs to the window for as long as it runs, and there are only ever as many as
        /// the palette has colours.
        internal static SolidBrush Fill(Color colour)
        {
            SolidBrush found;
            int key = colour.ToArgb();
            if (brushes.TryGetValue(key, out found)) return found;
            found = new SolidBrush(colour);
            // A theme or a High Contrast change is what ever puts a new colour in here, so this holds a
            // palette's worth. Past that they go, handles and all, rather than being left to a finaliser.
            if (brushes.Count > 256)
            {
                foreach (SolidBrush old in brushes.Values) old.Dispose();
                brushes.Clear();
            }
            brushes[key] = found;
            return found;
        }

        private static readonly Dictionary<string, Size> measured = new Dictionary<string, Size>();

        /// `TextRenderer.MeasureText`, remembered. The same label is measured several times in one layout
        /// pass - a table asks for its preferred size at width 1, at 0 and at the real width, and a page
        /// settles in up to four passes - and a Korean label is measured again every pass, because
        /// `WrapLabel` wraps the text itself and so never reaches Label's own measurement cache.
        internal static Size Measure(string text, Font font, int width, TextFormatFlags format)
        {
            if (font == null) return TextRenderer.MeasureText(text ?? "", font, new Size(width, int.MaxValue), format);
            string key = width.ToString(System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         ((int)format).ToString(System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         font.Name + "|" +
                         font.SizeInPoints.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         ((int)font.Style).ToString(System.Globalization.CultureInfo.InvariantCulture) + "|" + text;
            Size found;
            if (measured.TryGetValue(key, out found)) return found;
            found = TextRenderer.MeasureText(text ?? "", font, new Size(width, int.MaxValue), format);
            if (measured.Count > 4096) measured.Clear();
            measured[key] = found;
            return found;
        }

        /// Whether a line of `text` may end at `at`, before its character there.
        private static bool BreaksAt(string text, int at)
        {
            if (at >= text.Length) return true;
            if (at <= 0 || Space(text[at - 1])) return false;
            if (Space(text[at])) return true;
            return BreaksAnywhere(text[at - 1]) || BreaksAnywhere(text[at]);
        }

        // One paragraph onto `lines`, a line at a time: each as long as fits, ending where a line may end.
        private static void WrapParagraph(string text, Font font, int width, TextFormatFlags line, StringBuilder lines)
        {
            var ended = new List<string>();
            int start = 0, fits = -1;
            var unbounded = new Size(int.MaxValue, int.MaxValue);
            for (int at = 1; at <= text.Length; at++)
            {
                if (!BreaksAt(text, at)) continue;
                string candidate = text.Substring(start, at - start).TrimEnd(' ', '\t', '\u3000');
                if (candidate.Length == 0) continue;
                if (TextRenderer.MeasureText(candidate, font, unbounded, line).Width <= width)
                {
                    fits = at;
                    continue;
                }
                // Too wide: the line ends where it last fitted - or, a word wider than the whole line, after it.
                int end = fits > start ? fits : at;
                ended.Add(text.Substring(start, end - start).TrimEnd(' ', '\t', '\u3000'));
                start = end;
                while (start < text.Length && Space(text[start])) start++;
                fits = -1;
                at = start;
            }
            if (start < text.Length || ended.Count == 0) ended.Add(text.Substring(start));
            CarryEmbeddings(ended);
            lines.Append(string.Join("\n", ended.ToArray()));
        }

        /// A line break ends a paragraph, and with it every embedding open in it (LRE, RLE, LRO, RLO): a value embedded in
        /// a sentence written right to left (Mirror.Embed) that a line ends inside - a version with a space in it - is
        /// closed (PDF) at the end of that line and opened again where the next one starts, so its two halves keep their
        /// own direction, as they did on one paragraph's lines. Each mark is drawn as nothing.
        private static void CarryEmbeddings(List<string> ended)
        {
            var open = new List<char>();
            for (int index = 0; index < ended.Count; index++)
            {
                string carried = new string(open.ToArray());
                foreach (char c in ended[index])
                {
                    if (c == '\u202A' || c == '\u202B' || c == '\u202D' || c == '\u202E') open.Add(c);
                    else if (c == '\u202C' && open.Count > 0) open.RemoveAt(open.Count - 1);
                }
                ended[index] = carried + ended[index] + (index < ended.Count - 1 ? new string('\u202C', open.Count) : "");
            }
        }
    }

    /// How a change moves (v0.6.5): brand's one transition, MOTION["transition_ms"] - the 160 ms the
    /// panel's stylesheet emits as --transition - on brand's one curve, MOTION["ease"] (Brand.Ease, the
    /// panel's --transition-ease, the popup's brand.ease()), the same on every surface. It is an ease-out:
    /// a switch leaves at once and settles softly. A press and its release (v0.6.23) take brand's one shorter time,
    /// MOTION["press_ms"] (Press; --transition-press), on the same curve.
    ///
    /// Nothing moves when motion is reduced (Soft.ReduceMotion: this product's setting, Windows'
    /// animation effects, High Contrast), in any design, nor where it cannot be seen; the change is then
    /// immediate.
    internal static class Motion
    {
        /// A frame, in milliseconds: the soft scroll bar's glide rate.
        internal const int Interval = 15;

        internal static int Duration
        {
            get { return Brand.TransitionMs; }
        }

        /// A press and its release (v0.6.23): brand's press_ms.
        internal static int Press
        {
            get { return Brand.TransitionPressMs; }
        }

        /// The eased progress for `t` of the way through the time, both from 0 to 1: brand's curve.
        internal static double Ease(double t)
        {
            return Brand.Ease(t);
        }

        /// Whether `control` may animate a change now: motion is not reduced (Soft.ReduceMotion), and it is on screen - its own window visible (Soft.Shown) and every
        /// control it is in (Visible): a switch on a page or section not shown is not seen, and its change is
        /// immediate.
        internal static bool Allowed(Control control)
        {
            if (control == null || Soft.ReduceMotion || !control.IsHandleCreated || !Soft.Shown(control) || !control.Visible) return false;
            Form form = control.FindForm();
            return form == null || (form.Visible && form.WindowState != FormWindowState.Minimized);
        }

        /// The same for a popup that is just being shown or has just been hidden (a menu), whose window is not yet, or no
        /// longer, on the screen to be asked about, and which only ever opens over a window that is there.
        internal static bool AllowedPopup(Control popup)
        {
            return popup != null && !Soft.ReduceMotion && popup.IsHandleCreated;
        }

        private static readonly System.Diagnostics.Stopwatch ambientClock = new System.Diagnostics.Stopwatch();
        private static bool ambient;

        /// Whether what moves by itself - the one looping motion the window has, the status light's breath - stands still
        /// for now (v0.6.23, standard H13 as the taskbar mark has always read it): battery saver is on, or this session is
        /// locked or disconnected. Asked of Windows at most once a second, so it costs a loop nothing. A one-shot response
        /// to a click does not ask: it ends by itself in 160 ms.
        internal static bool Ambient
        {
            get
            {
                if (ambientClock.IsRunning && ambientClock.ElapsedMilliseconds < 1000) return ambient;
                ambientClock.Restart();
                ambient = AskAmbient(TaskbarMark.BatterySaverOn) || AskAmbient(TaskbarMark.SessionLockedOn);
                return ambient;
            }
        }

        /// The next question goes to Windows, for a probe that has just stood its own answer in.
        internal static void AskAmbientAgain()
        {
            ambientClock.Reset();
        }

        private static bool AskAmbient(Func<bool> question)
        {
            try { return question != null && question(); }
            catch (Exception) { return false; }
        }
    }

    /// What a control shows in one state (v0.6.23): its body's fill and hairline, its words, and - where it has one -
    /// the small part that says which state it is in (a choice's radio mark, Classic's tab underline). A colour may be
    /// see-through: a tab that is resting has no body at all, and fades one in from nothing.
    internal struct SurfaceLook
    {
        internal readonly Color Fill, Edge, Ink, Mark;

        internal SurfaceLook(Color fill, Color edge, Color ink) : this(fill, edge, ink, Color.Empty) { }

        internal SurfaceLook(Color fill, Color edge, Color ink, Color mark)
        {
            Fill = fill;
            Edge = edge;
            Ink = ink;
            Mark = mark;
        }

        /// `colour`, see through altogether: where a part fades in from, or out to, nothing.
        internal static Color None(Color colour)
        {
            return Color.FromArgb(0, colour);
        }

        internal bool Same(SurfaceLook other)
        {
            return Fill.ToArgb() == other.Fill.ToArgb() && Edge.ToArgb() == other.Edge.ToArgb() &&
                   Ink.ToArgb() == other.Ink.ToArgb() && Mark.ToArgb() == other.Mark.ToArgb();
        }

        internal static SurfaceLook Between(SurfaceLook from, SurfaceLook to, double amount)
        {
            return new SurfaceLook(Channels(from.Fill, to.Fill, amount), Channels(from.Edge, to.Edge, amount),
                            Channels(from.Ink, to.Ink, amount), Channels(from.Mark, to.Mark, amount));
        }

        // Soft.Mix, with the alpha mixed too. A part with nothing behind it keeps the colour it is going to.
        private static Color Channels(Color from, Color to, double amount)
        {
            if (amount <= 0.0) return from;
            if (amount >= 1.0) return to;
            int a = (int)Math.Round(from.A + (to.A - from.A) * amount);
            Color rgb = from.A == 0 ? to : to.A == 0 ? from : Soft.Mix(from, to, amount);
            return Color.FromArgb(a, rgb.R, rgb.G, rgb.B);
        }
    }

    /// One control's change of state, gliding (v0.6.23, the design audit's shared piece): the control says what each state
    /// looks like (the Func it hands in), says when its state has changed (Changed), and paints Now. One Transition per
    /// control, repainting its own body and nothing else - no layout, no shadow, no bitmap, a timer only while it moves -
    /// mixing what was showing into what its state now says, so a change that reverses half way leaves from where it is.
    /// At rest Now is exactly what the state says, asked afresh each paint: nothing is held that could be read as stuck.
    /// Every design and theme takes it alike; with motion reduced, Windows' animation off, in High Contrast, or out of
    /// sight (Motion.Allowed) the change is immediate. A shadow cannot fade (its templates have no alpha path,
    /// Elevation), so a control swaps its shadow at the moment of the change and this carries the colours.
    internal sealed class SoftSurfaceGlide : IDisposable
    {
        private readonly Control owner;
        private readonly Func<SurfaceLook> state;
        private readonly Transition time;
        private SurfaceLook from, target;
        private bool known;

        internal SoftSurfaceGlide(Control owner, Func<SurfaceLook> state)
        {
            this.owner = owner;
            this.state = state;
            time = new Transition(owner, 1.0);
        }

        /// What it repaints each frame when that is not the whole control: asked each frame, so a control resized while it
        /// glides repaints where it is now.
        internal Func<Rectangle> Where { set { time.Where = value; } }

        /// Whether it is on its way; its timer runs only then.
        internal bool Running { get { return time.Running; } }

        /// How far through the change it is, 0 to 1, eased: 1 at rest.
        internal double Progress { get { return time.Running ? time.Value : 1.0; } }

        /// What to paint now.
        internal SurfaceLook Now
        {
            get
            {
                SurfaceLook next = state();
                if (time.Running) return SurfaceLook.Between(from, next, time.Value);
                target = next;
                known = true;
                return next;
            }
        }

        /// The control's state has changed: glide from what is showing to what it now says, in `milliseconds`.
        internal void Changed(int milliseconds)
        {
            SurfaceLook next = state();
            if (known && next.Same(target)) return;
            SurfaceLook showing = !known ? next : time.Running ? SurfaceLook.Between(from, target, time.Value) : target;
            bool animate = known && Motion.Allowed(owner);
            from = showing;
            target = next;
            known = true;
            time.Jump(0.0);
            time.To(1.0, animate, milliseconds);
        }

        /// The same, in brand's transition.
        internal void Changed()
        {
            Changed(Motion.Duration);
        }

        public void Dispose()
        {
            time.Dispose();
        }
    }

    /// One value gliding to a new target over brand's transition, repainting part of its owner each
    /// frame and nothing else: no layout, and no timer left running once it has arrived.
    internal sealed class Transition : IDisposable
    {
        private readonly Control owner;
        private readonly Timer timer = new Timer();
        private readonly System.Diagnostics.Stopwatch clock = new System.Diagnostics.Stopwatch();
        private double from, to;
        private int length = Motion.Duration;

        internal Transition(Control owner, double value)
        {
            this.owner = owner;
            from = to = value;
            timer.Interval = Motion.Interval;
            timer.Tick += delegate { Tick(); };
        }

        /// How many transitions in this window are on their way: a picture is taken only while none is
        /// (SettingsForm.WatchForStill). Counted on the window's own thread, where every one runs.
        internal static int Moving;

        /// v0.6.26 (audit-apng M6): the clock every transition runs on. Live (-1) - what every window a person opens has, and
        /// never set by the product itself - is the wall clock: each glide its own Stopwatch and timer, as ever. Only a
        /// picture's frames set it (gui/WindowRender.cs, build/motion/InstallerRender.cs), as HaloDot.StillSweepMs is set for
        /// the sweep: the frame's moment on the picture's clock, in ms, so a glide begun at one frame's moment is drawn at
        /// each later frame's, from where it was to where it goes on brand's curve - no timer, nothing counted as Moving, the
        /// same picture on any machine. Arrived (-2): a frame being set up as it already stands (a window opened again for
        /// a picture), where every change is there at once.
        internal static double RenderMs = Live;
        internal const double Live = -1, Arrived = -2;

        // The picture's moment this glide began at, or -1: on the wall clock, or not on its way.
        private double renderStart = -1;

        // Under a picture's clock: how far it is on its way, in ms, and whether it is.
        private double RenderElapsed { get { return RenderMs >= 0 && renderStart >= 0 ? Math.Max(0.0, RenderMs - renderStart) : length; } }
        private bool RenderRunning { get { return renderStart >= 0 && RenderMs >= 0 && RenderMs - renderStart < length; } }

        private void Run()
        {
            if (timer.Enabled) return;
            timer.Start();
            Moving++;
        }

        private void Halt()
        {
            if (!timer.Enabled) return;
            timer.Stop();
            Moving--;
        }

        /// What the owner repaints each frame, in its coordinates; the whole of it when empty.
        internal Rectangle Area;

        /// What the owner repaints each frame, worked out each frame, in place of Area: for a part that may move while
        /// it glides, as a row of a list that scrolls does. Nothing is repainted when it answers an empty rectangle - the
        /// part is not on screen.
        internal Func<Rectangle> Where;

        /// Where it is now.
        internal double Value
        {
            get
            {
                if (RenderMs != Live) return RenderAt();
                if (!timer.Enabled) return to;
                double t = clock.Elapsed.TotalMilliseconds / Math.Max(1, length);
                return t >= 1.0 ? to : from + (to - from) * Motion.Ease(t);
            }
        }

        /// How long it has been on its way, in milliseconds.
        internal double ElapsedMs { get { return RenderMs != Live ? RenderElapsed : clock.Elapsed.TotalMilliseconds; } }

        // Where it is at the picture's moment: from where it was when it began, eased, and where it goes once over.
        private double RenderAt()
        {
            if (!RenderRunning) return to;
            double t = RenderElapsed / Math.Max(1, length);
            return t >= 1.0 ? to : from + (to - from) * Motion.Ease(t);
        }

        /// Where it is going.
        internal double Target { get { return to; } }

        /// Whether it is on its way; its timer runs only then (under a picture's clock, no timer: until its moment is over).
        internal bool Running { get { return RenderMs != Live ? RenderRunning : timer.Enabled; } }

        /// Sends it to `target`: gliding there from wherever it is when `animate`, there at once otherwise.
        internal void To(double target, bool animate)
        {
            To(target, animate, Motion.Duration);
        }

        /// The same, in `milliseconds` rather than brand's transition.
        internal void To(double target, bool animate, int milliseconds)
        {
            if (RenderMs != Live) { RenderTo(target, animate, milliseconds); return; }
            double now = Value;
            to = target;
            length = milliseconds;
            if (!animate || now == target)
            {
                Halt();
                from = target;
                Repaint();
                return;
            }
            from = now;
            clock.Reset();
            clock.Start();
            Run();
            Repaint();
        }

        // The same under a picture's clock: begun at the frame's moment, never a timer - at once where it was not to glide,
        // or where the frame is set up arrived.
        private void RenderTo(double target, bool animate, int milliseconds)
        {
            double now = Value;
            Halt();
            to = target;
            length = milliseconds;
            if (!animate || now == target || RenderMs < 0)
            {
                from = target;
                renderStart = -1;
            }
            else
            {
                from = now;
                renderStart = RenderMs;
            }
            Repaint();
        }

        /// Stands it at `value` without a repaint: where a glide that is about to start starts from.
        internal void Jump(double value)
        {
            Halt();
            from = to = value;
            renderStart = -1;
        }

        private void Tick()
        {
            if (clock.Elapsed.TotalMilliseconds >= length || owner.IsDisposed || !Soft.Shown(owner) || !owner.Visible)
            {
                Halt();
                from = to;
            }
            Repaint();
        }

        private void Repaint()
        {
            if (owner.IsDisposed || !owner.IsHandleCreated) return;
            if (Where != null)
            {
                Rectangle part = Where();
                if (!part.IsEmpty) owner.Invalidate(part);
            }
            else if (Area.IsEmpty) owner.Invalidate();
            else owner.Invalidate(Area);
        }

        public void Dispose()
        {
            Halt();
            timer.Dispose();
        }
    }
}
