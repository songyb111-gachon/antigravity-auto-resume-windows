// Codex Auto Resume - lists, and the clipping that keeps their rows inside the card.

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
    /// A label whose lines end where the popup's and the panel's do (Soft.Wrap): Korean between its words,
    /// never inside one - a help line, a note, a value. Text without Korean, read left to right, is measured and
    /// drawn by Label itself, exactly as before; with Korean, or (v0.6.27) read right to left or in a language
    /// written right to left (Soft.BreaksItself), as Label would draw it, only broken where a line may end.
    internal class WrapLabel : Label, ISkeletonFace
    {
        // ---------------------------------------------------------------- the skeleton (gui/SoftSkeleton.cs)
        private SkeletonWait skeleton;

        /// The wait whose skeleton this value shows while its words are not there yet: for the wait's first moments its
        /// ground alone, then a bar SkeletonWidth wide where the words go, fading as they come (SkeletonWait). Its Text -
        /// what a screen reader says - is what it always was.
        internal SkeletonWait Skeleton
        {
            get { return skeleton; }
            set
            {
                skeleton = value;
                if (value != null) value.Add(this);
            }
        }

        /// How wide its bar is, in pixels, its padding aside: while the wait is on, it is laid out at least this wide.
        internal int SkeletonWidth = Soft.Px(96);

        Rectangle ISkeletonFace.SkeletonArea { get { return ClientRectangle; } }

        void ISkeletonFace.SkeletonChanged()
        {
            // Laid out again with its words' width or its bar's, with whatever else is laid out now (a page held from
            // laying itself out while it is written lays this out with it).
            if (Parent != null && AutoSize) Parent.PerformLayout(this, "PreferredSize");
        }

        /// Where its bar is, in its own coordinates: on the first line of its words, at its reading start.
        internal Rectangle SkeletonBar()
        {
            int room = Math.Max(0, ClientSize.Width - Padding.Horizontal);
            int wide = Math.Min(SkeletonWidth, room);
            int line = Math.Min(Math.Max(1, ClientSize.Height - Padding.Vertical), Font.Height);
            int high = Math.Min(AntigravityAutoResume.Skeleton.BarHeight(Font), line);
            int x = Mirror.Of(this) ? ClientSize.Width - Padding.Right - wide : Padding.Left;
            return new Rectangle(x, Padding.Top + (line - high) / 2, wide, high);
        }

        private Color SkeletonGround()
        {
            for (Control at = this; at != null; at = at.Parent)
                if (at.BackColor.A == 255) return at.BackColor;
            return Palette.Card;
        }
        /// How Label draws its text (ControlPaint.CreateTextFormatFlags): wrapped as a text box, in its
        /// alignment, with an ellipsis if it ends in one and its mnemonic as it is set.
        internal TextFormatFlags Format
        {
            get
            {
                TextFormatFlags flags = TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl;
                const ContentAlignment middle = ContentAlignment.MiddleLeft | ContentAlignment.MiddleCenter | ContentAlignment.MiddleRight;
                const ContentAlignment bottom = ContentAlignment.BottomLeft | ContentAlignment.BottomCenter | ContentAlignment.BottomRight;
                const ContentAlignment centre = ContentAlignment.TopCenter | ContentAlignment.MiddleCenter | ContentAlignment.BottomCenter;
                const ContentAlignment right = ContentAlignment.TopRight | ContentAlignment.MiddleRight | ContentAlignment.BottomRight;
                if ((TextAlign & middle) != 0) flags |= TextFormatFlags.VerticalCenter;
                else if ((TextAlign & bottom) != 0) flags |= TextFormatFlags.Bottom;
                if ((TextAlign & centre) != 0) flags |= TextFormatFlags.HorizontalCenter;
                else if ((TextAlign & right) != 0) flags |= TextFormatFlags.Right;
                if (AutoEllipsis) flags |= TextFormatFlags.EndEllipsis;
                if (!UseMnemonic) flags |= TextFormatFlags.NoPrefix;
                else if (!ShowKeyboardCues) flags |= TextFormatFlags.HidePrefix;
                // v0.6.20: mirrored as Label mirrors itself (RtlTranslateAlignment), read right to left (Mirror).
                return Mirror.Words(Mirror.Of(this), flags);
            }
        }

        /// Its text in the lines it is drawn in `width` wide inside its padding (Soft.Wrap).
        internal string Lines(int width)
        {
            return LabelsOwn ? Text : Soft.Wrap(Text, Font, width, Format);
        }

        /// v0.6.27: whether Label measures and draws this text itself whatever Soft.BreaksItself says: drawn by GDI+
        /// (UseCompatibleTextRendering, what a window gets that never asks for GDI - a layout audit's PowerShell), Label
        /// wraps text with Graphics.DrawString, in its own lines and line height, and only Korean is broken here, as
        /// before. Soft.Wrap measures with GDI - TextRenderer, which a window that asks for it draws with (SettingsApp,
        /// SetupWindow) - and a mirrored path read left to right by GDI+ and right to left by GDI was 21 px high one way
        /// and 15 the other (the setup window's Installed in, test_setup_mirrored).
        private bool LabelsOwn
        {
            get { return UseCompatibleTextRendering && !Soft.SplitsWords(Text); }
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            Size words = WordsSize(proposedSize);
            if (skeleton != null && skeleton.Waiting) words.Width = Math.Max(words.Width, SkeletonWidth + Padding.Horizontal);
            return words;
        }

        private Size WordsSize(Size proposedSize)
        {
            // v0.6.27: a mirrored label too (Soft.BreaksItself) - read right to left, Windows counts the space a line ends at,
            // so Label's answers disagreed with themselves: Arabic help.theme 590 px wide and two lines high unbounded, and
            // three lines high at 590 (v0.6.20, measured). Broken here, a line fits without its space, at any width asked.
            if (LabelsOwn) return Remembered(proposedSize);
            if (!Soft.BreaksItself(Text, Format)) return Remembered(proposedSize);
            // As Label answers - a width of 0 or 1 is none - measured in the lines it is drawn in.
            int width = proposedSize.Width > 1 ? proposedSize.Width : int.MaxValue;
            if (MaximumSize.Width > 0) width = Math.Min(width, MaximumSize.Width);
            int inner = width == int.MaxValue ? int.MaxValue : Math.Max(1, width - Padding.Horizontal);
            Size text = Soft.Measure(Lines(inner), Font, inner, Format);
            var size = new Size(text.Width + Padding.Horizontal, text.Height + Padding.Vertical);
            if (MaximumSize.Width > 0) size.Width = Math.Min(size.Width, MaximumSize.Width);
            if (MaximumSize.Height > 0) size.Height = Math.Min(size.Height, MaximumSize.Height);
            return new Size(Math.Max(size.Width, MinimumSize.Width), Math.Max(size.Height, MinimumSize.Height));
        }

        // ---------------------------------------------------------------- Label's own answer, remembered
        // v0.6.17: Label's measurement of text without Korean, remembered for the whole process. Label keeps what it
        // measured only for itself and forgets it when its text or font changes, and the Advanced page builds its
        // cards anew each time a capability is opened or a read comes back - so the same help line was measured at the
        // same width again and again, about 235,000 times in one layout audit for some 3,000 different answers. In
        // Chinese and Japanese each of those is a wrapped GDI measurement that borrows glyphs from a linked face, 10 to
        // 45 ms where English takes 1.5, and one click on the page waited about 2 s for it. What is drawn is unchanged:
        // the answer is Label's own, given again only for a label that would ask exactly the same question.

        /// How many times Label itself was asked (base.GetPreferredSize) for text without Korean: the misses of the
        /// remembered answers. Read by tests/test_wrap_measure_cache.py.
        internal static long LabelMeasures;

        /// The remembered answers, at most RememberedMost of them: past that they are all let go, as Soft.Measure's are.
        private static readonly Dictionary<MeasureKey, Size> remembered = new Dictionary<MeasureKey, Size>();
        internal const int RememberedMost = 8192;

        internal static int RememberedCount
        {
            get { return remembered.Count; }
        }

        /// Label's answer for this label at `proposedSize`, from an earlier label that asked the same question where there
        /// was one. A label being disposed, or one with an image, is asked itself every time.
        private Size Remembered(Size proposedSize)
        {
            if (IsDisposed || Disposing || Image != null)
            {
                LabelMeasures++;
                return base.GetPreferredSize(proposedSize);
            }
            var key = new MeasureKey(this, proposedSize);
            Size found;
            if (remembered.TryGetValue(key, out found)) return found;
            LabelMeasures++;
            found = base.GetPreferredSize(proposedSize);
            if (remembered.Count >= RememberedMost) remembered.Clear();
            remembered[key] = found;
            return found;
        }

        /// Everything Label.GetPreferredSize reads: the label's kind (a subclass may change its frame), its text and
        /// font, the size asked and its minimum and maximum, its padding and border, how its text is laid out (Format:
        /// alignment, ellipsis, mnemonic, keyboard cues), whether it sizes itself, its flat style, its reading order and
        /// whether it measures with GDI+ - and nothing else, so two labels with one key are answered alike.
        private struct MeasureKey : IEquatable<MeasureKey>
        {
            private readonly Type kind;
            private readonly string text, face;
            private readonly float points;
            private readonly int style, unit, charSet;
            private readonly bool vertical, autoSize, compatible;
            private readonly Size proposed, least, most;
            private readonly Padding padding;
            private readonly int format, border, flat, reading;
            private readonly int hash;

            internal MeasureKey(WrapLabel label, Size proposedSize)
            {
                Font font = label.Font;
                kind = label.GetType();
                text = label.Text ?? "";
                face = font.Name;
                points = font.SizeInPoints;
                style = (int)font.Style;
                unit = (int)font.Unit;
                charSet = font.GdiCharSet;
                vertical = font.GdiVerticalFont;
                autoSize = label.AutoSize;
                compatible = label.UseCompatibleTextRendering;
                proposed = proposedSize;
                least = label.MinimumSize;
                most = label.MaximumSize;
                padding = label.Padding;
                format = (int)label.Format;
                border = (int)label.BorderStyle;
                flat = (int)label.FlatStyle;
                reading = (int)label.RightToLeft;
                unchecked
                {
                    int h = text.GetHashCode();
                    h = h * 31 + face.GetHashCode();
                    h = h * 31 + points.GetHashCode();
                    h = h * 31 + proposed.GetHashCode();
                    h = h * 31 + most.GetHashCode();
                    h = h * 31 + padding.GetHashCode();
                    h = h * 31 + format;
                    hash = h;
                }
            }

            public bool Equals(MeasureKey other)
            {
                return hash == other.hash && kind == other.kind && points == other.points && style == other.style &&
                       unit == other.unit && charSet == other.charSet && vertical == other.vertical &&
                       autoSize == other.autoSize && compatible == other.compatible && proposed == other.proposed &&
                       least == other.least && most == other.most && padding == other.padding && format == other.format &&
                       border == other.border && flat == other.flat && reading == other.reading &&
                       string.Equals(face, other.face, StringComparison.Ordinal) &&
                       string.Equals(text, other.text, StringComparison.Ordinal);
            }

            public override bool Equals(object other)
            {
                return other is MeasureKey && Equals((MeasureKey)other);
            }

            public override int GetHashCode()
            {
                return hash;
            }
        }

        protected override void OnPaint(PaintEventArgs e)
        {
            if (skeleton == null)
            {
                PaintWords(e);
                return;
            }
            // A wait's first moments: its ground alone (Label painted it). Then the bar in place of the words; as they come,
            // the words with the bar fading over them.
            bool waiting = skeleton.Waiting;
            double strength = skeleton.Strength;
            if (waiting && strength <= 0.0) return;
            if (!waiting) PaintWords(e);
            if (strength > 0.0) AntigravityAutoResume.Skeleton.PaintBar(e.Graphics, this, SkeletonBar(), SkeletonGround(), strength);
        }

        private void PaintWords(PaintEventArgs e)
        {
            if (LabelsOwn || !Soft.BreaksItself(Text, Format))
            {
                base.OnPaint(e);
                return;
            }
            var face = new Rectangle(Padding.Left, Padding.Top, Math.Max(0, ClientSize.Width - Padding.Horizontal),
                                     Math.Max(0, ClientSize.Height - Padding.Vertical));
            // Label's disabled ink (TextRenderer.DisabledTextColor), High Contrast as the window reads it.
            Color ink = Enabled ? ForeColor
                      : Palette.Contrast ? SystemColors.GrayText
                      : BackColor.GetBrightness() < SystemColors.Control.GetBrightness() ? ControlPaint.Dark(BackColor)
                      : SystemColors.ControlDark;
            TextRenderer.DrawText(e.Graphics, Lines(face.Width), Font, face, ink, Format);
        }
    }

    /// The version, and after it the edition that runs as quiet secondary text: the save bar's version and
    /// Diagnostics' Version row (v0.6.11). The owner's decision of 2026-10-02 on "v0.6.11 · Standard": no separator,
    /// the edition a space of the version's font after it, smaller (Soft.AsidePoints), in the theme's secondary
    /// colour whichever edition it is - Advanced is not blue - and with its baseline on the version's, not centred
    /// beside it. The panel's heading says it the same way (panel.css, .edition).
    ///
    /// Its Text is the whole line, "v0.6.11 Standard", which is what a screen reader reads and what anything that
    /// measures the label's text measures; it is drawn in two runs. Without an edition - or with a Text set some
    /// other way - it is the WrapLabel it always was, letter for letter.
    internal sealed class VersionLabel : WrapLabel
    {
        private string version = "", edition;
        private Font aside, asideOf;

        internal VersionLabel()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint, true);
        }

        /// The version and the edition's word (null or "" for none), shown together.
        internal void Set(string versionText, string editionText)
        {
            version = versionText ?? "";
            edition = string.IsNullOrEmpty(editionText) ? null : editionText;
            ShowRuns();
        }

        private void ShowRuns()
        {
            string text = edition == null || shortened ? version : version + " " + edition;
            if (Text != text) Text = text;
            else Invalidate();
        }

        private bool shortened;

        /// v0.6.24-beta.2: the version alone, the edition kept for when there is room again (VersionPill, where the page
        /// tabs need the width). False everywhere else.
        internal bool Shortened
        {
            get { return shortened; }
            set
            {
                if (shortened == value) return;
                shortened = value;
                ShowRuns();
            }
        }

        /// The width it takes on one line with the edition, and with the version alone, its padding included.
        internal int WholeWidth
        {
            get
            {
                Rectangle versionBox, editionBox;
                bool below;
                return Arrange(int.MaxValue, out versionBox, out editionBox, out below).Width + Padding.Horizontal;
            }
        }

        internal int VersionWidth
        {
            get
            {
                Measure();
                return TextRenderer.MeasureText(version, Font, new Size(int.MaxValue, int.MaxValue), LineFormat).Width + Padding.Horizontal;
            }
        }

        internal string Version { get { return version; } }
        internal string Edition { get { return edition; } }

        /// The colour the edition is drawn in: the theme's secondary text, for every edition.
        internal static Color EditionColor { get { return Palette.Secondary; } }

        /// The colour the edition was last drawn in, for the tests; empty until it has been.
        internal Color EditionDrawn { get; private set; }

        /// Whether it is drawn in two runs: an edition, and the Text Set wrote.
        internal bool Split { get { return edition != null && Text == version + " " + edition; } }

        /// The edition's font: the label's own face, regular, at Soft.AsidePoints of the label's size.
        internal Font AsideFont
        {
            get
            {
                if (aside == null || !ReferenceEquals(asideOf, Font))
                {
                    if (aside != null) aside.Dispose();
                    asideOf = Font;
                    aside = new Font(Font.FontFamily, Soft.AsidePoints(Font.SizeInPoints), FontStyle.Regular,
                                     GraphicsUnit.Point, Font.GdiCharSet);
                }
                return aside;
            }
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && aside != null)
            {
                aside.Dispose();
                aside = null;
            }
            base.Dispose(disposing);
        }

        /// The version's line, as Label draws one line: its own padding, its mnemonic as it is set.
        private TextFormatFlags LineFormat
        {
            get { return TextFormatFlags.SingleLine | (UseMnemonic ? TextFormatFlags.Default : TextFormatFlags.NoPrefix); }
        }

        /// The edition's, without padding: one line beside the version, or wrapped under it (`below`).
        private TextFormatFlags EditionFormat(bool below)
        {
            return (below ? TextFormatFlags.WordBreak | TextFormatFlags.TextBoxControl : TextFormatFlags.SingleLine) |
                   TextFormatFlags.NoPadding | (UseMnemonic ? TextFormatFlags.Default : TextFormatFlags.NoPrefix);
        }

        /// The two runs in a face `width` wide (int.MaxValue: as wide as they ask), from the top left of what they
        /// make together, which is returned. The version as Label draws it, its own padding included, so its letters
        /// stand where they always stood; the edition without padding, a space of the version's font after the
        /// version's last letter, its top as far below the version's as its ascent is shorter - GDI's ascent of the
        /// font TextRenderer draws each in (Baseline) - so the two share a baseline, inside the version's line. Where
        /// the face is too narrow for both, the edition goes under the version (`below`), wrapped in what is left.
        internal Size Arrange(int width, out Rectangle versionBox, out Rectangle editionBox, out bool below)
        {
            Measure();
            versionBox = new Rectangle(0, 0, whole.Width, whole.Height);
            below = false;
            editionBox = Rectangle.Empty;
            if (edition == null) return whole;
            if (width == int.MaxValue || after + word.Width + pad <= width)
            {
                editionBox = new Rectangle(after, drop, word.Width, word.Height);
                return new Size(after + word.Width + pad, whole.Height);
            }
            below = true;
            int room = Math.Max(1, width - 2 * pad);
            TextFormatFlags wrap = EditionFormat(true);
            Size block = Soft.Measure(Soft.Wrap(edition, AsideFont, room, wrap), AsideFont, room, wrap);
            editionBox = new Rectangle(pad, whole.Height, room, block.Height);
            return new Size(Math.Max(whole.Width, pad + block.Width + pad), whole.Height + block.Height);
        }

        // What Arrange lays out, measured once for each font, words and format (a layout asks for the label's size
        // again and again, and Label caches its own measurement): the version's line with and without its padding, the
        // padding either side, where the edition starts - a space of the version's font after its last letter - how far
        // below the version's top the edition's is, and the edition's line.
        private Font measuredFont;
        private string measuredVersion, measuredEdition;
        private TextFormatFlags measuredFormat;
        private Size whole, word;
        private int pad, after, drop;

        private void Measure()
        {
            TextFormatFlags line = LineFormat;
            if (ReferenceEquals(measuredFont, Font) && measuredVersion == version && measuredEdition == edition &&
                measuredFormat == line)
                return;
            var unbounded = new Size(int.MaxValue, int.MaxValue);
            whole = TextRenderer.MeasureText(version, Font, unbounded, line);
            if (edition != null)
            {
                TextFormatFlags bare = line | TextFormatFlags.NoPadding;
                int letters = TextRenderer.MeasureText(version, Font, unbounded, bare).Width;
                int space = TextRenderer.MeasureText("x x", Font, unbounded, bare).Width
                          - TextRenderer.MeasureText("xx", Font, unbounded, bare).Width;
                pad = Math.Max(0, (whole.Width - letters) / 2);
                after = pad + letters + Math.Max(1, space);
                word = TextRenderer.MeasureText(edition, AsideFont, unbounded, EditionFormat(false));
                drop = Baseline(Font) - Baseline(AsideFont);
            }
            measuredFont = Font;
            measuredVersion = version;
            measuredEdition = edition;
            measuredFormat = line;
        }

        public override Size GetPreferredSize(Size proposedSize)
        {
            if (!Split) return base.GetPreferredSize(proposedSize);
            // As WrapLabel answers: a width of 0 or 1 is none, and the label's maximum holds.
            int width = proposedSize.Width > 1 ? proposedSize.Width : int.MaxValue;
            if (MaximumSize.Width > 0) width = Math.Min(width, MaximumSize.Width);
            int inner = width == int.MaxValue ? int.MaxValue : Math.Max(1, width - Padding.Horizontal);
            Rectangle versionBox, editionBox;
            bool below;
            Size text = Arrange(inner, out versionBox, out editionBox, out below);
            var size = new Size(text.Width + Padding.Horizontal, text.Height + Padding.Vertical);
            if (MaximumSize.Width > 0) size.Width = Math.Min(size.Width, MaximumSize.Width);
            if (MaximumSize.Height > 0) size.Height = Math.Min(size.Height, MaximumSize.Height);
            return new Size(Math.Max(size.Width, MinimumSize.Width), Math.Max(size.Height, MinimumSize.Height));
        }

        /// Where the two runs are drawn in the label as it stands: the block Arrange makes, placed in the label's
        /// face as its TextAlign places text.
        internal void Placed(out Rectangle versionBox, out Rectangle editionBox, out bool below)
        {
            var face = new Rectangle(Padding.Left, Padding.Top, Math.Max(0, ClientSize.Width - Padding.Horizontal),
                                     Math.Max(0, ClientSize.Height - Padding.Vertical));
            Size block = Arrange(face.Width, out versionBox, out editionBox, out below);
            // v0.6.20: mirrored, the version stands at the block's right and the edition left of it, and the block where
            // Label puts its text (Mirror).
            bool mirrored = Mirror.Of(this);
            versionBox = Mirror.Box(mirrored, block.Width, versionBox);
            editionBox = Mirror.Box(mirrored, block.Width, editionBox);
            ContentAlignment align = Mirror.Align(mirrored, TextAlign);
            const ContentAlignment middle = ContentAlignment.MiddleLeft | ContentAlignment.MiddleCenter | ContentAlignment.MiddleRight;
            const ContentAlignment bottom = ContentAlignment.BottomLeft | ContentAlignment.BottomCenter | ContentAlignment.BottomRight;
            const ContentAlignment centre = ContentAlignment.TopCenter | ContentAlignment.MiddleCenter | ContentAlignment.BottomCenter;
            const ContentAlignment right = ContentAlignment.TopRight | ContentAlignment.MiddleRight | ContentAlignment.BottomRight;
            int x = (align & centre) != 0 ? face.X + (face.Width - block.Width) / 2
                  : (align & right) != 0 ? face.Right - block.Width : face.X;
            int y = (align & middle) != 0 ? face.Y + (face.Height - block.Height) / 2
                  : (align & bottom) != 0 ? face.Bottom - block.Height : face.Y;
            versionBox.Offset(x, y);
            editionBox.Offset(x, y);
        }

        /// v0.6.26 (audit D11): how far below its place it draws its words now, 0 to below 1 device pixel - the rest of a
        /// pixel of the pill's nudge (PillHint.Offset, VersionPill.Shift).
        internal float Shift;

        protected override void OnPaint(PaintEventArgs e)
        {
            if (Shift <= 0.01f)
            {
                Words(e, false);
                return;
            }
            // Drawn as ever into a picture of itself, laid that much lower: the words move by less than a pixel. Onto its own
            // ground (opaque): GDI draws words over nothing it knows in a picture without ClearType - grey, and heavier than
            // the same words at rest beside it on the screen (measured at 100 %, Microsoft Sans Serif and Segoe UI: a stem's
            // column 15 where at rest it was 242-339 in ClearType's colours), so the words changed look for the whole nudge.
            using (var picture = new Bitmap(Math.Max(1, Width), Math.Max(1, Height)))
            {
                using (Graphics g = Graphics.FromImage(picture))
                {
                    g.Clear(BackColor);
                    Words(new PaintEventArgs(g, ClientRectangle), true);
                }
                e.Graphics.Clear(BackColor);
                GraphicsState state = e.Graphics.Save();
                e.Graphics.InterpolationMode = InterpolationMode.Bilinear;
                e.Graphics.PixelOffsetMode = PixelOffsetMode.Half;
                e.Graphics.DrawImage(picture, new RectangleF(0f, Shift, picture.Width, picture.Height),
                                     new RectangleF(0f, 0f, picture.Width, picture.Height), GraphicsUnit.Pixel);
                e.Graphics.Restore(state);
            }
        }

        /// Its words; `opaque`, each on its own ground (BackColor), as into the picture a shifted label is drawn from.
        private void Words(PaintEventArgs e, bool opaque)
        {
            // Label's disabled ink (TextRenderer.DisabledTextColor), as WrapLabel draws it.
            Color disabled = Palette.Contrast ? SystemColors.GrayText
                           : BackColor.GetBrightness() < SystemColors.Control.GetBrightness() ? ControlPaint.Dark(BackColor)
                           : SystemColors.ControlDark;
            Color ink = Enabled ? ForeColor : disabled;
            if (!Split)
            {
                if (!opaque)
                {
                    base.OnPaint(e);
                    return;
                }
                // As Label draws it (WrapLabel.Format, in its padding), on its ground.
                var face = new Rectangle(Padding.Left, Padding.Top, Math.Max(0, ClientSize.Width - Padding.Horizontal),
                                         Math.Max(0, ClientSize.Height - Padding.Vertical));
                TextRenderer.DrawText(e.Graphics, Lines(face.Width), Font, face, ink, BackColor, Format);
                return;
            }
            Rectangle versionBox, editionBox;
            bool below;
            Placed(out versionBox, out editionBox, out below);
            Color quiet = Enabled ? EditionColor : disabled;
            if (opaque) TextRenderer.DrawText(e.Graphics, version, Font, versionBox, ink, BackColor, LineFormat);
            else TextRenderer.DrawText(e.Graphics, version, Font, versionBox, ink, LineFormat);
            TextFormatFlags format = Mirror.Words(Mirror.Of(this), EditionFormat(below));
            string word = below ? Soft.Wrap(edition, AsideFont, Math.Max(1, editionBox.Width), format) : edition;
            // The edition after the version, whose ground it is drawn on starts after the version's last letter.
            if (opaque) TextRenderer.DrawText(e.Graphics, word, AsideFont, editionBox, quiet, BackColor, format);
            else TextRenderer.DrawText(e.Graphics, word, AsideFont, editionBox, quiet, format);
            EditionDrawn = quiet;
        }

        // ------------------------------------------------------------------ the baseline

        [StructLayout(LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private struct TextMetric
        {
            public int Height, Ascent, Descent, InternalLeading, ExternalLeading, AveCharWidth, MaxCharWidth, Weight,
                       Overhang, DigitizedAspectX, DigitizedAspectY;
            public char FirstChar, LastChar, DefaultChar, BreakChar;
            public byte Italic, Underlined, StruckOut, PitchAndFamily, CharacterSet;
        }

        private const int LogPixelsY = 90;
        private static readonly Dictionary<string, int> baselines = new Dictionary<string, int>();

        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")] private static extern int GetDeviceCaps(IntPtr dc, int index);
        [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr dc, IntPtr gdiObject);
        [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr gdiObject);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern IntPtr CreateFontW(int height, int width, int escapement, int orientation, int weight,
            uint italic, uint underline, uint strikeOut, uint charSet, uint outPrecision, uint clipPrecision,
            uint quality, uint pitchAndFamily, string face);
        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern bool GetTextMetricsW(IntPtr dc, out TextMetric metric);

        /// How far below the top of its line TextRenderer sets the baseline of `font`: GDI's ascent of the font
        /// TextRenderer makes of it - its face, its em in pixels rounded up at the measuring DC's DPI, bold or not
        /// (WindowsFont.FromFont) - selected into a DC like TextRenderer's own measuring one. Asked once per font.
        internal static int Baseline(Font font)
        {
            string face = font.FontFamily.Name;
            if (face.Length > 1 && face[0] == '@') face = face.Substring(1);
            string key = face + "|" + font.SizeInPoints.ToString("R", System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         ((int)font.Style).ToString(System.Globalization.CultureInfo.InvariantCulture) + "|" +
                         font.GdiCharSet.ToString(System.Globalization.CultureInfo.InvariantCulture);
            lock (baselines)
            {
                int known;
                if (baselines.TryGetValue(key, out known)) return known;
                // Should Windows not answer: the face's own ascent at the font's height, as GDI+ has it.
                int found = (int)Math.Round(font.GetHeight() * font.FontFamily.GetCellAscent(font.Style)
                                            / font.FontFamily.GetLineSpacing(font.Style));
                IntPtr dc = CreateCompatibleDC(IntPtr.Zero);
                if (dc != IntPtr.Zero)
                {
                    try
                    {
                        int pixels = (int)Math.Ceiling(GetDeviceCaps(dc, LogPixelsY) * font.SizeInPoints / 72f);
                        IntPtr made = CreateFontW(-pixels, 0, 0, 0, (font.Style & FontStyle.Bold) != 0 ? 700 : 400,
                                                  (font.Style & FontStyle.Italic) != 0 ? 1u : 0u,
                                                  (font.Style & FontStyle.Underline) != 0 ? 1u : 0u,
                                                  (font.Style & FontStyle.Strikeout) != 0 ? 1u : 0u,
                                                  font.GdiCharSet, 0, 0, 0, 0, face);
                        if (made != IntPtr.Zero)
                        {
                            IntPtr previous = SelectObject(dc, made);
                            try
                            {
                                TextMetric metric;
                                if (GetTextMetricsW(dc, out metric)) found = metric.Ascent;
                            }
                            finally
                            {
                                SelectObject(dc, previous);
                                DeleteObject(made);
                            }
                        }
                    }
                    finally { DeleteDC(dc); }
                }
                baselines[key] = found;
                return found;
            }
        }
    }

    /// v0.6.24-beta.2 (the owner's decision of 2026-11-16): the version and the edition's word in a small raised pill at
    /// the end of the page tabs, where the footer that held them is gone - quieter than a tab, the window's own text size,
    /// in the secondary colour, the raised controls' lift and a pill's radius. Not a tab and never reached by the Tab key;
    /// a press on it is a press on the version (SettingsForm.VersionPressed), and a screen reader is told the version and
    /// the edition whether or not the edition fits beside it (VersionLabel.Shortened).
    internal sealed class VersionPill : Panel, ISoftLifted
    {
        private readonly VersionLabel label;
        private readonly LiftTracker tracker;

        internal VersionPill(VersionLabel label)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            SetStyle(ControlStyles.Selectable, false);
            TabStop = false;
            BackColor = Palette.Raised;
            this.label = label;
            // As wide as its words, in the middle of the pill (OnLayout): the layout audit holds it to what it asks for.
            label.AutoSize = true;
            label.Dock = DockStyle.None;
            label.TextAlign = ContentAlignment.MiddleLeft;
            label.Margin = new Padding(0);
            label.Padding = new Padding(0);
            label.BackColor = Palette.Raised;
            label.TabStop = false;
            Controls.Add(label);
            AccessibleRole = AccessibleRole.StaticText;
            label.TextChanged += delegate { Tell(); };
            tracker = new LiftTracker(this, "control");
            Tell();
        }

        /// The room inside it round the words: 4 by 11 px, as the decision's pill has it.
        internal static Padding Inner { get { return new Padding(Soft.Px(11), Soft.Px(4), Soft.Px(11), Soft.Px(4)); } }

        /// How wide it is with the edition, and with the version alone.
        internal int WholeWidth { get { return label.WholeWidth + Inner.Horizontal; } }
        internal int VersionWidth { get { return label.VersionWidth + Inner.Horizontal; } }

        /// As tall as its words' line and its inner room.
        internal int PillHeight
        {
            get { return label.GetPreferredSize(Size.Empty).Height + Inner.Vertical; }
        }

        protected override void OnLayout(LayoutEventArgs levent)
        {
            base.OnLayout(levent);
            Size words = label.GetPreferredSize(Size.Empty);
            if (label.Size != words) label.Size = words;
            // v0.6.24 (the owner, 2026-11-18): centred by its ink, not its line - the version's digit tops to its baseline
            // (it has no descenders) on the face's middle, as measured (InkRows), at every scaling. Its line box centred
            // left 9 px above the ink and 7 below at 150 %.
            int top, bottom;
            int y = InkRows(out top, out bottom) ? (int)Math.Round((ClientSize.Height - (top + bottom + 1)) / 2.0, MidpointRounding.AwayFromZero)
                                                 : (ClientSize.Height - words.Height) / 2;
            y = Math.Max(0, Math.Min(y, ClientSize.Height - words.Height));
            var at = new Point(Math.Max(0, (ClientSize.Width - words.Width) / 2), y);
            if (label.Location != at) label.Location = at;
        }

        // The rows the label's words ink, measured as it draws them, kept by what decides them.
        private string inkKey;
        private int inkTop, inkBottom;
        private bool inkFound;

        /// The first and last rows of the label that its words ink, in the label's own pixels: its text drawn as Label draws
        /// it (WrapLabel.Format, its padding) into a picture of the label's size, black on white, and the rows read. False
        /// where there is nothing to draw.
        internal bool InkRows(out int top, out int bottom)
        {
            Size size = label.Size;
            string text = label.Text ?? "";
            string key = text + "|" + System.Runtime.CompilerServices.RuntimeHelpers.GetHashCode(label.Font) + "|" + size + "|" +
                         label.Padding + "|" + (int)label.Format;
            if (key != inkKey)
            {
                inkKey = key;
                inkFound = false;
                if (text.Length > 0 && size.Width > 0 && size.Height > 0)
                {
                    using (var picture = new Bitmap(size.Width, size.Height))
                    {
                        using (Graphics g = Graphics.FromImage(picture))
                        {
                            g.Clear(SystemColors.Window);
                            var face = new Rectangle(label.Padding.Left, label.Padding.Top, Math.Max(0, size.Width - label.Padding.Horizontal),
                                                     Math.Max(0, size.Height - label.Padding.Vertical));
                            TextRenderer.DrawText(g, text, label.Font, face, SystemColors.WindowText, SystemColors.Window, label.Format);
                        }
                        int ground = picture.GetPixel(0, 0).ToArgb();
                        inkTop = -1;
                        for (int row = 0; row < size.Height; row++)
                            for (int column = 0; column < size.Width; column++)
                                if (picture.GetPixel(column, row).ToArgb() != ground)
                                {
                                    if (inkTop < 0) inkTop = row;
                                    inkBottom = row;
                                    break;
                                }
                        inkFound = inkTop >= 0;
                    }
                }
            }
            top = inkTop;
            bottom = inkBottom;
            return inkFound;
        }

        internal VersionLabel Label { get { return label; } }

        /// Its name and its label's: the version and the edition, shortened or not.
        internal void Tell()
        {
            string said = label.Edition == null ? label.Version : label.Version + " " + label.Edition;
            if (AccessibleName != said) AccessibleName = said;
            if (label.AccessibleName != said) label.AccessibleName = said;
        }

        string ISoftLifted.Lift { get { return "control"; } }
        float ISoftLifted.Radius { get { return Height / 2f; } }
        Rectangle ISoftLifted.Face { get { return ClientRectangle; } }
        bool ISoftLifted.Ring { get { return false; } }

        /// v0.6.24: its hint on a special day (PillHint), whose ring it draws just inside its edge; null in a window built for
        /// nothing but its looks.
        internal PillHint Hint;

        private float shift;

        /// v0.6.26 (audit D11): how far below its place it draws itself now - its body, its ring and its words - 0 to below
        /// 1 device pixel: the rest of a pixel of its hint's nudge (PillHint.Offset), so it moves smoothly where it is
        /// placed in whole pixels.
        internal float Shifted { get { return shift; } }

        internal void Shift(float down)
        {
            down = Math.Max(0f, Math.Min(0.999f, down));
            if (Math.Abs(down - shift) < 0.005f) return;
            shift = down;
            label.Shift = down;
            Invalidate();
            label.Invalidate();
        }

        protected override void OnPaintBackground(PaintEventArgs e)
        {
            float radius = Height / 2f;
            if (shift <= 0.01f) Ground.PaintBehind(this, e.Graphics, ClientRectangle, radius);
            else Ground.PaintArea(this, e.Graphics, ClientRectangle);
            GraphicsState state = e.Graphics.Save();
            if (shift > 0.01f) e.Graphics.TranslateTransform(0f, shift);
            Soft.Body(e.Graphics, ClientRectangle, radius, Palette.Raised, Palette.Line, (string)null);
            if (Hint != null) Hint.PaintRing(e.Graphics, ClientRectangle, radius);
            e.Graphics.Restore(state);
        }

        protected override void Dispose(bool disposing)
        {
            if (disposing && Hint != null) Hint.Dispose();
            base.Dispose(disposing);
        }

        /// What it holds lifted again where it moves or shows (LiftTracker).
        internal void Lifted() { tracker.Update(); }
    }

    /// A list whose rows are drawn by the page that owns it, double-buffered so a five-second
    /// refresh does not flicker.
    /// The row under the pointer in a list (v0.6.23): which one, and how far its flat tint has come. A list's rows stay flat
    /// hairline rows: this is a colour, no lift and no radius, on the one row, repainted alone by one Transition - the row
    /// arriving and the row it left, which goes back as the other comes. The selected row is the page's, and is instant.
    internal sealed class RowGlow : IDisposable
    {
        private readonly ListView list;
        private readonly Transition time;
        private int row = -1, left = -1;

        internal RowGlow(ListView list)
        {
            this.list = list;
            time = new Transition(list, 1.0);
            time.Where = delegate { return Rectangle.Union(Bounds(row), Bounds(left)); };
            list.MouseMove += delegate(object sender, MouseEventArgs e) { Over(RowAt(e.Location)); };
            list.MouseLeave += delegate { Over(-1); };
        }

        /// The row it is on, or -1.
        internal int Row { get { return row; } }

        /// Whether it is on its way; its timer runs only then.
        internal bool Running { get { return time.Running; } }

        /// How far the tint of row `index` has come, 0 to 1.
        internal double Amount(int index)
        {
            if (index == row) return time.Value;
            return index == left ? 1.0 - time.Value : 0.0;
        }

        private int RowAt(Point point)
        {
            ListViewItem item = list.GetItemAt(point.X, point.Y);
            return item == null ? -1 : item.Index;
        }

        private Rectangle Bounds(int index)
        {
            if (index < 0 || index >= list.Items.Count || !list.IsHandleCreated) return Rectangle.Empty;
            Rectangle bounds = list.GetItemRect(index, ItemBoundsPortion.Entire);
            bounds.X = 0;
            bounds.Width = list.ClientSize.Width;
            return bounds;
        }

        internal void Over(int index)
        {
            if (index == row) return;
            // A row still on its way back when another is left is simply back.
            Rectangle gone = time.Running ? Bounds(left) : Rectangle.Empty;
            left = row;
            row = index;
            time.Jump(0.0);
            time.To(1.0, Motion.Allowed(list), Motion.Press);
            if (!gone.IsEmpty) list.Invalidate(gone);
        }

        public void Dispose()
        {
            time.Dispose();
        }
    }

    /// The feel of the switches a list draws in a column of its own (v0.6.23, the second round's F7: Pending's Auto-resume),
    /// as every SoftCheck switch has it and as the popup's switch for the same conversation does: the well comes up while the
    /// pointer is on the switch's cell, the knob widens while it is held down there (or Space is held on its row), and while
    /// the change it sent is awaited the switch fades halfway into its row - only once BusyHold's moment is over with the call
    /// still running, as a button turned off for a call does, so a call answered in time shows nothing. The knob itself moves
    /// only when the reply has been read (the caller's glide, FollowResumeSwitches). Each row is the caller's key - a record's
    /// id - and where its switch is now the caller's `cell`, asked each frame, so a list that scrolls is followed. Paint only:
    /// no layout, no bitmap, a timer only while something moves; with motion reduced or the list out of sight, at once.
    internal sealed class ListSwitchFeel : IBusyFace, IDisposable
    {
        private readonly Control list;
        private readonly Func<string, Rectangle> cell;
        private readonly Func<bool> stillWaiting;
        private readonly Transition hot, down;
        private readonly Dictionary<string, Transition> awaited = new Dictionary<string, Transition>();
        private readonly HashSet<string> holding = new HashSet<string>();
        private string hotKey, hotLeft, downKey;

        /// `stillWaiting` answers whether a call is still running when BusyHold's moment ends: the moment also ends when the
        /// last call is over, and then nothing fades.
        internal ListSwitchFeel(Control list, Func<string, Rectangle> cell, Func<bool> stillWaiting)
        {
            this.list = list;
            this.cell = cell;
            this.stillWaiting = stillWaiting;
            hot = new Transition(list, 1.0);
            hot.Where = delegate { return Both(Cell(hotKey), Cell(hotLeft)); };
            down = new Transition(list, 0.0);
            down.Where = delegate { return Cell(downKey); };
        }

        private Rectangle Cell(string key)
        {
            return key == null || list.IsDisposed ? Rectangle.Empty : cell(key);
        }

        private static Rectangle Both(Rectangle one, Rectangle other)
        {
            if (one.IsEmpty) return other;
            return other.IsEmpty ? one : Rectangle.Union(one, other);
        }

        /// The switch whose cell the pointer is on, or null.
        internal string Hot { get { return hotKey; } }

        /// Whether anything of it is on its way; a timer runs only then (for the tests).
        internal bool Running
        {
            get
            {
                if (hot.Running || down.Running) return true;
                foreach (Transition fade in awaited.Values) if (fade.Running) return true;
                return false;
            }
        }

        /// How far the switch of `key` has come up under the pointer, 0 to 1.
        internal double Hover(string key)
        {
            if (key == null) return 0.0;
            if (key == hotKey) return hot.Value;
            return key == hotLeft ? 1.0 - hot.Value : 0.0;
        }

        /// How far it is held down, 0 to 1.
        internal double Press(string key)
        {
            return key != null && key == downKey ? down.Value : 0.0;
        }

        /// How live it is drawn, 1 at rest and 0 halfway into its row while its change is awaited.
        internal double Live(string key)
        {
            Transition fade;
            return key != null && awaited.TryGetValue(key, out fade) ? fade.Value : 1.0;
        }

        /// The pointer is on the switch of `key` now, or on none (null).
        internal void Over(string key)
        {
            if (key == hotKey) return;
            // Off its cell a switch held down is let go, as a SoftCheck is when the pointer leaves it.
            if (downKey != null && key != downKey) Held(null);
            Rectangle gone = hot.Running ? Cell(hotLeft) : Rectangle.Empty;
            hotLeft = hotKey;
            hotKey = key;
            hot.Jump(0.0);
            hot.To(1.0, Motion.Allowed(list));
            if (!gone.IsEmpty) list.Invalidate(gone);
        }

        /// The switch of `key` is held down now, or none is (null).
        internal void Held(string key)
        {
            if (key == null)
            {
                if (downKey != null) down.To(0.0, Motion.Allowed(list), Motion.Press);
                return;
            }
            if (key != downKey)
            {
                Rectangle was = Cell(downKey);
                downKey = key;
                down.Jump(0.0);
                if (!was.IsEmpty) list.Invalidate(was);
            }
            down.To(1.0, Motion.Allowed(list), Motion.Press);
        }

        /// The change the switch of `key` sent is awaited (`on`), or its answer has come.
        internal void Awaiting(string key, bool on)
        {
            if (key == null) return;
            if (!on)
            {
                holding.Remove(key);
                Fade(key, 1.0);
                return;
            }
            // For BusyHold's moment it looks as it did; a call over by then has shown nothing.
            if (BusyHold.Join(this))
            {
                holding.Add(key);
                return;
            }
            Fade(key, 0.0);
        }

        void IBusyFace.HoldEnded()
        {
            var keys = new List<string>(holding);
            holding.Clear();
            if (stillWaiting != null && !stillWaiting()) return;
            foreach (string key in keys) Fade(key, 0.0);
        }

        private void Fade(string key, double to)
        {
            Transition fade;
            if (!awaited.TryGetValue(key, out fade))
            {
                if (to >= 1.0) return;
                fade = new Transition(list, 1.0);
                string row = key;
                fade.Where = delegate { return Cell(row); };
                awaited[key] = fade;
            }
            fade.To(to, Motion.Allowed(list));
        }

        /// The row of `key` has left the list.
        internal void Forget(string key)
        {
            Transition fade;
            if (key != null && awaited.TryGetValue(key, out fade))
            {
                fade.Dispose();
                awaited.Remove(key);
            }
            holding.Remove(key ?? "");
            if (key == hotKey) hotKey = null;
            if (key == hotLeft) hotLeft = null;
            if (key == downKey) downKey = null;
        }

        public void Dispose()
        {
            hot.Dispose();
            down.Dispose();
            foreach (Transition fade in awaited.Values) fade.Dispose();
            awaited.Clear();
        }
    }

    internal sealed class SoftList : ListView, ISkeletonFace
    {
        private const int WM_SIZE = 0x0005;
        private const int WM_PAINT = 0x000F;
        private const int WM_STYLECHANGED = 0x007D;
        private const int WM_KEYDOWN = 0x0100;
        private const int WM_HSCROLL = 0x0114;
        private const int WM_VSCROLL = 0x0115;
        private const int WM_MOUSEWHEEL = 0x020A;
        private const int WM_MOUSEHWHEEL = 0x020E;

        internal SoftList()
        {
            SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.AllPaintingInWmPaint, true);
            Glow = new RowGlow(this);
            Disposed += delegate { Glow.Dispose(); };
        }

        /// The row under the pointer (DrawCell).
        internal readonly RowGlow Glow;

        // ---------------------------------------------------------------- rows held while the window is made
        // v0.6.23 (the second round, idlefix2): a list made ready ahead (SettingsForm.PrepareNext) has its rows before
        // its window, and making the window inserted every one of them in that one step: History's list with its 200
        // rows held the window's thread for up to 450 ms, and the header's light and every glide with it (measured
        // 2026-11-13, months of data). So its rows are taken out just before its window is made (HoldRows) and put
        // back a slice at a time after (PutBackRows), its painting held from the first slice to the last - the same
        // rows, in the same order, chosen and focused as they were. Anything that reads or writes the rows meanwhile
        // has them all put back first (SettingsForm.Selected, FillList, ShowUnreadable, ShowPage).
        private ListViewItem[] heldRows;
        private bool[] heldChosen, heldFocused;
        private int heldBack;
        private bool redrawHeld, puttingBack;
        private const int WM_SETREDRAW = 0x000B;

        /// Whether rows are held aside (HoldRows) and not yet all put back.
        internal bool HoldsRows
        {
            get { return heldRows != null; }
        }

        /// Takes the rows out of a list whose window is not yet made, to be put back once it is; false, and nothing
        /// taken, when the window is made or there are no rows to hold.
        internal bool HoldRows()
        {
            if (heldRows != null || IsHandleCreated || IsDisposed || Items.Count == 0) return false;
            heldRows = new ListViewItem[Items.Count];
            Items.CopyTo(heldRows, 0);
            heldChosen = new bool[heldRows.Length];
            heldFocused = new bool[heldRows.Length];
            for (int i = 0; i < heldRows.Length; i++)
            {
                heldChosen[i] = heldRows[i].Selected;
                heldFocused[i] = heldRows[i].Focused;
            }
            heldBack = 0;
            Items.Clear();
            return true;
        }

        /// Puts held rows back, in their order, until `milliseconds` have gone (at least a few rows each time); true
        /// once all are back. Painting is held from the first row put back to the last by the window's own switch
        /// (WM_SETREDRAW): ListView's BeginUpdate keeps every row added under it until EndUpdate and inserts them all
        /// there, in one step again.
        internal bool PutBackRows(int milliseconds)
        {
            if (heldRows == null) return true;
            // Asked again from inside a slice - a row chosen again tells the list's SelectedIndexChanged, whose handler
            // reads the rows (SettingsForm.Selected): the slice under way goes on, and the rows it has put back are read.
            if (puttingBack) return false;
            if (IsDisposed)
            {
                heldRows = null;
                return true;
            }
            puttingBack = true;
            try
            {
                if (heldBack == 0 && IsHandleCreated && Soft.OwnVisible(this))
                {
                    SendHeaderMessage(Handle, WM_SETREDRAW, IntPtr.Zero, IntPtr.Zero);
                    redrawHeld = true;
                }
                var slice = System.Diagnostics.Stopwatch.StartNew();
                do
                {
                    int from = heldBack, count = Math.Min(heldRows.Length - from, 8);
                    var some = new ListViewItem[count];
                    Array.Copy(heldRows, from, some, 0, count);
                    heldBack = from + count;
                    Items.AddRange(some);
                    for (int i = from; i < from + count; i++)
                    {
                        if (heldRows[i].Selected != heldChosen[i]) heldRows[i].Selected = heldChosen[i];
                        if (heldFocused[i] && !heldRows[i].Focused) heldRows[i].Focused = true;
                    }
                }
                while (heldBack < heldRows.Length && slice.ElapsedMilliseconds < milliseconds);
                if (heldBack < heldRows.Length) return false;
                heldRows = null;
                heldChosen = heldFocused = null;
                if (redrawHeld && IsHandleCreated)
                {
                    SendHeaderMessage(Handle, WM_SETREDRAW, (IntPtr)1, IntPtr.Zero);
                    Invalidate();
                }
                redrawHeld = false;
                // Laid out once more with every row in it (WM_SIZE, as a resize lays the list out), as making its window
                // with its rows laid it out: its header, which a picture pinned at another scale is told the height of
                // (PinnedHeader), stood 2 px taller over rows put back into a list made empty, and the soft scroll bar of
                // the list's host (SoftListHost, told by ScrollChanged) kept the thumb of the empty list.
                if (IsHandleCreated)
                {
                    Size client = ClientSize;
                    SendHeaderMessage(Handle, WM_SIZE, IntPtr.Zero, (IntPtr)(((client.Height & 0xFFFF) << 16) | (client.Width & 0xFFFF)));
                }
                return true;
            }
            finally { puttingBack = false; }
        }

        /// Puts every held row back at once.
        internal void PutBackRows()
        {
            PutBackRows(int.MaxValue);
        }

        protected override void OnHandleCreated(EventArgs e)
        {
            base.OnHandleCreated(e);
            // The header's paints answered by the list (HeaderPaint), on every list. Held by the list as pinnedHeader is.
            headerPaint = HeaderPaint.Attach(this);
            // v0.6.20: only in a picture drawn at a scale pinned apart from this machine's (SettingsForm.RenderPinned). Held
            // by the list (v0.6.24-beta.2): a NativeWindow nothing refers to is collected, and its window let go with it.
            if (SettingsForm.RenderPinned) pinnedHeader = PinnedHeader.Attach(this);
        }

        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr SendHeaderMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        [DllImport("user32.dll")]
        private static extern int GetDpiForWindow(IntPtr window);

        [DllImport("gdi32.dll")]
        private static extern IntPtr CreateCompatibleDC(IntPtr dc);

        [DllImport("gdi32.dll")]
        private static extern bool DeleteDC(IntPtr dc);

        [DllImport("gdi32.dll")]
        private static extern IntPtr SelectObject(IntPtr dc, IntPtr item);

        [DllImport("gdi32.dll")]
        private static extern bool DeleteObject(IntPtr item);

        [DllImport("gdi32.dll", CharSet = CharSet.Unicode)]
        private static extern bool GetTextMetricsW(IntPtr dc, out HeaderMetric metric);

        [StructLayout(LayoutKind.Sequential, CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
        private struct HeaderMetric
        {
            public int Height, Ascent, Descent, InternalLeading, ExternalLeading, AveCharWidth, MaxCharWidth, Weight,
                       Overhang, DigitizedAspectX, DigitizedAspectY;
            public char FirstChar, LastChar, DefaultChar, BreakChar;
            public byte Italic, Underlined, StruckOut, PitchAndFamily, Set;
        }

        /// v0.6.20: the list's column header as tall as Windows makes it on a monitor of the pinned scale. Windows lays the
        /// header out at the DPI of the monitor the list is on - its text's height and a margin it scales with that DPI -
        /// and the window draws everything else at the pinned scale (SettingsForm.AdoptRenderScale): on a 200 % laptop a
        /// picture pinned at 150 % had its headers 2 px taller, and every row under them 2 px lower, than a window on a
        /// 150 % monitor. The header's answer to HDM_LAYOUT is taken, its margin - what it gives beyond the font's height -
        /// scaled from the monitor's DPI to the pinned scale, and the list told that height instead.
        ///
        /// The list holds it (pinnedHeader). Until v0.6.24-beta.2 nothing did: a garbage collection took it and let the
        /// header go, whose next layout was Windows' own again - History's header 2 px taller in one picture than in another
        /// of the same page, as a collection came before or after it was laid out (the beta.2 pictures' motion fidelity).
        private PinnedHeader pinnedHeader;

        private sealed class PinnedHeader : NativeWindow
        {
            private const int LVM_GETHEADER = 0x101F;
            private const int HDM_LAYOUT = 0x1205;
            private readonly SoftList list;

            private PinnedHeader(SoftList list) { this.list = list; }

            internal static PinnedHeader Attach(SoftList list)
            {
                IntPtr header = SendHeaderMessage(list.Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero);
                if (header == IntPtr.Zero) return null;
                var pinned = new PinnedHeader(list);
                pinned.AssignHandle(header);
                // Laid out again now, with this answering (WM_SIZE, as a resize lays the header out).
                Size client = list.ClientSize;
                SendHeaderMessage(list.Handle, 0x0005, IntPtr.Zero, (IntPtr)(((client.Height & 0xFFFF) << 16) | (client.Width & 0xFFFF)));
                return pinned;
            }

            protected override void WndProc(ref Message m)
            {
                base.WndProc(ref m);
                if (m.Msg != HDM_LAYOUT || m.LParam == IntPtr.Zero) return;
                try
                {
                    // HDLAYOUT: the rectangle the header and the rows share, and where the header goes (WINDOWPOS).
                    IntPtr area = Marshal.ReadIntPtr(m.LParam);
                    IntPtr place = Marshal.ReadIntPtr(m.LParam, IntPtr.Size);
                    if (area == IntPtr.Zero || place == IntPtr.Zero) return;
                    // WINDOWPOS: hwnd, hwndInsertAfter, x, y, cx, cy, flags.
                    int cyAt = 2 * IntPtr.Size + 12;
                    int given = Marshal.ReadInt32(place, cyAt);
                    int wanted = Pinned(given);
                    if (wanted == given) return;
                    Marshal.WriteInt32(place, cyAt, wanted);
                    // RECT: left, top, right, bottom - the rows start under the header.
                    Marshal.WriteInt32(area, 4, Marshal.ReadInt32(area, 4) + wanted - given);
                }
                catch (Exception) { /* a picture's header at Windows' height: a pixel or two off, never a failure */ }
            }

            /// The header's height `given` at the monitor's DPI, at the pinned scale: the font's height, and the margin
            /// scaled from that DPI to the scale.
            private int Pinned(int given)
            {
                int dpi = GetDpiForWindow(Handle);
                if (given <= 0 || dpi < 48) return given;
                double scale = SettingsForm.DisplayScale * 96.0;
                if (Math.Abs(scale - dpi) < 0.5) return given;
                int text = TextHeight(list.Font);
                if (text <= 0 || text >= given) return given;
                return text + (int)Math.Round((given - text) * scale / dpi);
            }

            private static int TextHeight(Font font)
            {
                IntPtr dc = CreateCompatibleDC(IntPtr.Zero);
                if (dc == IntPtr.Zero) return 0;
                IntPtr made = font.ToHfont();
                try
                {
                    IntPtr previous = SelectObject(dc, made);
                    HeaderMetric metric;
                    bool read = GetTextMetricsW(dc, out metric);
                    SelectObject(dc, previous);
                    return read ? metric.Height : 0;
                }
                finally
                {
                    DeleteObject(made);
                    DeleteDC(dc);
                }
            }
        }

        // ---------------------------------------------------------------- the header's own paint
        // A list's column header could stand black across the list for a frame, or for as long as the work after a page
        // switch or a snapshot lasted, over the skeleton and then over the rows, in both themes and mirrored. Two things
        // left it so. The list's own paint (PaintOwn) makes its header wait no more and draws it into its buffer, but the
        // header's place reached a composited pass's surface black when WS_CLIPCHILDREN was put back before the buffer was
        // put down (EndPaintWithChildren); and the header, made to wait no more, painted itself only on the window's next
        // free turn.
        //
        // So the header never stays made to wait no more by anything but its own paint: the list's paint makes it wait
        // again once it is over (OweHeader), and it paints itself next whatever that paint put on the surface. Its paint
        // is answered here: its ground filled with the list's own (Card, as DrawHeader's columns are), its columns drawn
        // over it as the header draws them (WM_PRINTCLIENT: owner-drawn as ever, DrawHeader), into a buffer, then onto
        // the screen - whatever part it was asked for, nothing left as the surface held it. A paint of it asked for from
        // inside the list's own (the ListView's WM_PRINTCLIENT paints its header there and then when the header waits: a
        // paint nested in another, which throws a composited pass away) is made to wait no more there and again after it.
        private HeaderPaint headerPaint;

        /// How deep the list is in its own paint (PaintOwn) now, and whether its header was made to wait no more meanwhile and
        /// so is to be made to wait again once that paint is over (OweHeader).
        private int ownPaintDepth;
        private bool owedHeader;

        /// The header's paints, answered: a buffered paint over its ground, never one that leaves its place as it was.
        private sealed class HeaderPaint : NativeWindow
        {
            private const int WM_PAINT = 0x000F, WM_ERASEBKGND = 0x0014, WM_PRINTCLIENT = 0x0318, PRF_CLIENT = 0x0004;
            private const int LVM_GETHEADER = 0x101F;
            private readonly SoftList list;

            private HeaderPaint(SoftList list) { this.list = list; }

            internal static HeaderPaint Attach(SoftList list)
            {
                IntPtr header = SendHeaderMessage(list.Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero);
                if (header == IntPtr.Zero) return null;
                var paints = new HeaderPaint(list);
                paints.AssignHandle(header);
                return paints;
            }

            /// How many paints of the header were answered here, and how many were left for after the list's own paint:
            /// read by tests/test_gui_list_header_paint.py.
            internal int Painted, Deferred;

            protected override void WndProc(ref Message m)
            {
                if (m.Msg == WM_PAINT && m.WParam == IntPtr.Zero)
                {
                    if (list.ownPaintDepth > 0)
                    {
                        // Asked from inside the list's own paint: not painted there, and made to wait again after it
                        // (OweHeader) - its place drawn by the list's paint meanwhile.
                        ValidateRect(Handle, IntPtr.Zero);
                        list.owedHeader = true;
                        Deferred++;
                        m.Result = IntPtr.Zero;
                        return;
                    }
                    Paint();
                    m.Result = IntPtr.Zero;
                    return;
                }
                // Its ground is its paint's own (Paint): erased first, it would reach the screen on its own.
                if (m.Msg == WM_ERASEBKGND)
                {
                    m.Result = (IntPtr)1;
                    return;
                }
                base.WndProc(ref m);
            }

            /// The header whole: its ground, the list's own, then its columns over it. Nothing of what was there is left.
            internal void DrawInto(Graphics g, Size size)
            {
                g.FillRectangle(Soft.Fill(list.BackColor), 0, 0, size.Width, size.Height);
                IntPtr into = g.GetHdc();
                try { SendHeaderMessage(Handle, WM_PRINTCLIENT, into, (IntPtr)PRF_CLIENT); }
                finally { g.ReleaseHdc(into); }
            }

            private void Paint()
            {
                IntPtr paint = Marshal.AllocHGlobal(128);   // a PAINTSTRUCT is 72 bytes on x64
                try
                {
                    // Zeroed first: a BeginPaint that fails leaves no device context in it for EndPaint to give back.
                    for (int at = 0; at < 128; at += 8) Marshal.WriteInt64(paint, at, 0);
                    IntPtr dc = BeginPaint(Handle, paint);
                    try
                    {
                        HeaderRect client;
                        if (dc != IntPtr.Zero && GetClientRect(Handle, out client) && client.Right > 0 && client.Bottom > 0)
                        {
                            var size = new Size(client.Right, client.Bottom);
                            using (Graphics screen = Graphics.FromHdc(dc))
                            using (BufferedGraphics buffer = BufferedGraphicsManager.Current.Allocate(screen, new Rectangle(Point.Empty, size)))
                            {
                                DrawInto(buffer.Graphics, size);
                                buffer.Render(screen);
                            }
                        }
                        Painted++;
                    }
                    finally { EndPaint(Handle, paint); }
                }
                finally { Marshal.FreeHGlobal(paint); }
            }
        }

        /// How many paints of the header were answered by its HeaderPaint and how many were left for after the list's own
        /// paint, 0 and 0 without one: read by tests/test_gui_list_header_paint.py.
        internal int HeaderPainted { get { return headerPaint == null ? 0 : headerPaint.Painted; } }
        internal int HeaderDeferred { get { return headerPaint == null ? 0 : headerPaint.Deferred; } }

        [DllImport("user32.dll")]
        private static extern bool GetClientRect(IntPtr window, out HeaderRect rect);

        /// After anything that can move or resize what the list shows - a scroll either way, a key, a
        /// resize, a scroll bar coming or going, and every paint, which follows all of those.
        internal event EventHandler ScrollChanged;

        // v0.6.24 (the v0.6.23 final's live acceptance, I3): how deep the list is in its own messages, whether one of them
        // resized it, and whether DropKeptBar is at work.
        private int messageDepth;
        private bool resizedWithin, droppingBar;
        private const int GWL_STYLE = -16;
        private const int WS_HSCROLL = 0x00100000;

        [DllImport("user32.dll")]
        private static extern int GetWindowLong(IntPtr window, int index);

        /// Whether Windows shows its bar across the list's bottom under columns that fit it: the bar it turned on for
        /// columns wider than the list, and kept once they were fitted to it from inside its own handling of the size
        /// that made them too wide (DropKeptBar).
        internal bool KeptBar
        {
            get
            {
                if (!IsHandleCreated || View != View.Details || Columns.Count == 0 ||
                    (GetWindowLong(Handle, GWL_STYLE) & WS_HSCROLL) == 0) return false;
                int columns = 0;
                foreach (ColumnHeader column in Columns) columns += column.Width;
                return columns <= ClientSize.Width;
            }
        }

        /// v0.6.24 (the v0.6.23 final's live acceptance, I3: History's first fill showed a horizontal scroll bar under its
        /// rows for one frame). Rows put into a list whose columns were fitted to its whole width brought Windows' bar
        /// beside them, which narrowed the list by the bar's width; the columns, wider than the list by that much, brought
        /// Windows' bar across its bottom in the same step. The window fits them to the narrower list as it takes its width
        /// (SettingsForm.FitColumns, on ClientSizeChanged, inside Windows' own handling of the size), and Windows, which
        /// does not look at its bars again from inside that handling, kept the bar across under columns that fit. The
        /// list's host read it a turn later and laid its soft bar out along the bottom (SoftListHost.OverflowingAcross),
        /// until the list, laid out for that bar, made Windows look again and take it away, and the host laid itself out
        /// once more. Any narrowing that refits the columns did the same: the host given another size, the window made
        /// narrower. Now, once the list's outermost message is over - all of Windows' handling of the size, and the fit
        /// inside it - a bar kept under columns that fit is taken away at once, before anything is painted and before the
        /// host reads the list: its last column is set a pixel narrower and back, and Windows, told of a column's width
        /// from outside its handling of a size, looks at its bars again (a WM_SIZE of the same size does not make it look:
        /// measured 2026-11-16). Columns really wider than the list keep their bar.
        private void DropKeptBar()
        {
            if (droppingBar || IsDisposed || RecreatingHandle || !KeptBar) return;
            droppingBar = true;
            try
            {
                ColumnHeader last = Columns[Columns.Count - 1];
                int width = last.Width;
                if (width < 1) return;
                last.Width = width - 1;
                last.Width = width;
            }
            finally { droppingBar = false; }
        }

        // ---------------------------------------------------------------- a paint the list answers itself
        // Taken from Codex Auto Resume's v0.6.27 line (the maintainer, 2026-12-07, a screen recording of the installed
        // v0.6.26): every switch between History and Pending, both ways and every time, showed the page whole but the list's
        // body, solid black under its column header for 1-2 frames, then the page as it should be. A page shown is painted
        // offscreen and put on the window's surface in one go (SettingsForm.PaintAtOnce: WS_EX_COMPOSITED on the page host
        // for that paint), and the ListView's own paint inside that pass put nothing of its body into the pass's buffer -
        // black where nothing is painted - and asked to be painted again (measured: the list waited to be painted again
        // after its own WM_PAINT in the pass, with its native buffer on and off alike), so its rows came a frame or two
        // later in an ordinary paint. Now a paint that comes while a window around the list is composited is the list's
        // own: its ground, its rows and its header drawn into a buffer of its own (WM_PRINTCLIENT - how a picture of the
        // window draws a list too), and that buffer put into the pass. The same rows as ever, in the pass's frame; nothing
        // is left for a later one.
        private const int WM_ERASEBKGND = 0x0014, WM_PRINTCLIENT = 0x0318, PRF_CLIENT = 0x0004, LVM_GETHEADER = 0x101F;
        private const long WS_EX_COMPOSITED = 0x02000000;

        [DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
        private static extern IntPtr GetWindowLongPtr(IntPtr window, int index);

        [DllImport("user32.dll")]
        private static extern IntPtr BeginPaint(IntPtr window, IntPtr paint);

        [DllImport("user32.dll")]
        private static extern bool EndPaint(IntPtr window, IntPtr paint);

        [DllImport("user32.dll")]
        private static extern bool GetWindowRect(IntPtr window, out HeaderRect box);

        [DllImport("user32.dll")]
        private static extern int MapWindowPoints(IntPtr from, IntPtr to, ref HeaderRect box, int points);

        [StructLayout(LayoutKind.Sequential)]
        private struct HeaderRect
        {
            public int Left, Top, Right, Bottom;
        }

        /// How many paints the list has answered itself (PaintsItself): read by tests/test_gui_list_composited_paint.py.
        internal int OwnPaints;

        /// Whether a window around the list is composited now (WS_EX_COMPOSITED): a paint of the list is part of that
        /// window's one offscreen pass.
        internal bool ComposedAround
        {
            get
            {
                for (Control up = Parent; up != null; up = up.Parent)
                    if (up.IsHandleCreated && (GetWindowLongPtr(up.Handle, -20).ToInt64() & WS_EX_COMPOSITED) != 0) return true;
                return false;
            }
        }

        /// Whether the list answers its paints itself now rather than leaving them to the ListView: while a window around
        /// it is composited.
        private bool PaintsItself
        {
            get { return IsHandleCreated && !IsDisposed && !RecreatingHandle && (ComposedAround || SkeletonOnScreen); }
        }

        // ---------------------------------------------------------------- the skeleton (gui/SoftSkeleton.cs)
        // While the list waits for its first rows, a skeleton of them: rows as tall as its own, as many as fill what shows
        // under its header, a bar in each column inset as DrawCell insets a cell's words, the hairline under each row as
        // every row has - painted in its own paint (PaintOwn) over its ground, and over its rows as they fade in.
        private SkeletonWait skeleton;
        private const int HDM_GETITEMRECT = 0x1207;

        [DllImport("user32.dll", EntryPoint = "SendMessageW")]
        private static extern IntPtr SendRect(IntPtr window, int message, IntPtr wParam, ref HeaderRect rect);

        /// The wait whose skeleton the list shows (SkeletonWait); null for none.
        internal SkeletonWait Skeleton
        {
            get { return skeleton; }
            set
            {
                skeleton = value;
                if (value != null) value.Add(this);
            }
        }

        private bool SkeletonOnScreen
        {
            get { return skeleton != null && skeleton.OnScreen; }
        }

        Rectangle ISkeletonFace.SkeletonArea
        {
            get
            {
                Rectangle header = HeaderBounds;
                int top = header.IsEmpty ? 0 : Math.Max(0, header.Bottom);
                return new Rectangle(0, top, ClientSize.Width, Math.Max(0, ClientSize.Height - top));
            }
        }

        void ISkeletonFace.SkeletonChanged() { }

        /// The height the ListView gives a row of details when it has none to ask: its small image's height or its words'
        /// line, whichever is taller, and a pixel (what GetItemRect answers once it has rows).
        internal int EmptyRowHeight
        {
            get
            {
                int image = SmallImageList != null ? SmallImageList.ImageSize.Height : 0;
                return Math.Max(image, Font.Height) + 1;
            }
        }

        /// A row's height: a row's own, or EmptyRowHeight before there is one.
        internal int RowHeight
        {
            get
            {
                if (Items.Count > 0 && IsHandleCreated)
                {
                    int high = GetItemRect(0).Height;
                    if (high > 0) return high;
                }
                return EmptyRowHeight;
            }
        }

        /// Each column's place across the list, in its own coordinates, in the order the columns were declared: the header's
        /// own answer, so the columns' order (mirrored, MirrorColumns) and a sideways scroll are where they are.
        internal Rectangle[] ColumnPlaces()
        {
            var places = new Rectangle[Columns.Count];
            IntPtr header = IsHandleCreated ? SendHeaderMessage(Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero) : IntPtr.Zero;
            Rectangle bounds = HeaderBounds;
            for (int i = 0; i < places.Length; i++)
            {
                var box = new HeaderRect();
                if (header != IntPtr.Zero && SendRect(header, HDM_GETITEMRECT, (IntPtr)i, ref box) != IntPtr.Zero)
                    places[i] = new Rectangle(bounds.Left + box.Left, 0, box.Right - box.Left, 0);
            }
            return places;
        }

        /// Where the skeleton's bars are, in the list's coordinates: `rows` rows from under the header, one bar a column.
        internal List<Rectangle> SkeletonBars(out List<int> rowBottoms)
        {
            var bars = new List<Rectangle>();
            rowBottoms = new List<int>();
            Rectangle area = ((ISkeletonFace)this).SkeletonArea;
            int row = RowHeight;
            if (row <= 0 || area.Height <= 0) return bars;
            bool mirrored = Parent != null && Mirror.Of(Parent);
            Rectangle[] places = ColumnPlaces();
            int high = AntigravityAutoResume.Skeleton.BarHeight(Font);
            int count = (area.Height + row - 1) / row;
            for (int r = 0; r < count; r++)
            {
                int top = area.Top + r * row;
                rowBottoms.Add(top + row);
                for (int c = 0; c < places.Length; c++)
                {
                    Rectangle place = places[c];
                    if (place.Width <= 0) continue;
                    // DrawCell's inset: 10 before the words and 4 after, the other way round mirrored.
                    int start = place.Left + (mirrored ? Soft.Px(4) : Soft.Px(10));
                    int room = Math.Max(0, place.Width - Soft.Px(14));
                    int wide = Math.Max(Math.Min(room, Soft.Px(24)), (int)Math.Round(room * AntigravityAutoResume.Skeleton.Share(r, c)));
                    if (wide <= 0) continue;
                    int x = mirrored ? start + room - wide : start;
                    bars.Add(new Rectangle(x, top + (row - high) / 2, wide, high));
                }
            }
            return bars;
        }

        // The skeleton over what the paint holds so far, at its strength.
        private void PaintSkeleton(Graphics g)
        {
            double strength = skeleton == null ? 0.0 : skeleton.Strength;
            if (strength <= 0.0) return;
            List<int> bottoms;
            List<Rectangle> bars = SkeletonBars(out bottoms);
            Color line = Soft.Mix(BackColor, Palette.Line, strength);
            foreach (int bottom in bottoms)
                g.FillRectangle(Soft.Fill(line), 0, bottom - Soft.Hairline, ClientSize.Width, Soft.Hairline);
            foreach (Rectangle bar in bars) AntigravityAutoResume.Skeleton.PaintBar(g, this, bar, BackColor, strength);
        }

        /// The column header's place in the list, in the list's own coordinates; empty without one.
        internal Rectangle HeaderBounds
        {
            get
            {
                IntPtr header = IsHandleCreated ? SendHeaderMessage(Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero) : IntPtr.Zero;
                HeaderRect box;
                if (header == IntPtr.Zero || !GetWindowRect(header, out box)) return Rectangle.Empty;
                MapWindowPoints(IntPtr.Zero, Handle, ref box, 2);
                return Rectangle.FromLTRB(box.Left, box.Top, box.Right, box.Bottom);
            }
        }

        // The paint, answered: the list's ground, its rows as the ListView draws them (owner-drawn as ever, DrawCell) and its
        // column header as it draws itself (owner-drawn as ever, DrawHeader) into a buffer of the list's own, then that
        // buffer into what the paint was given.
        //
        // No window is painted inside the list's paint. Left to paint itself, the header was painted by the ListView there
        // and then as it answered WM_PRINTCLIENT - a WM_PAINT of the header nested inside the list's own BeginPaint - and
        // inside a composited pass that nested paint threw away what the list then put into the pass: its rows reached the
        // pass's buffer, yet the pass put the list's body on the window's surface pure black under a header drawn whole, at
        // the end of every switch to History or Pending, both themes (read back from the window's own surface,
        // tests/test_gui_list_composited_paint.py ListSurfaceTests). The ordinary paint the pass leaves after it drew the
        // rows, so the black was seen only when the screen took a frame before that paint - 1 switch in 10 on the
        // maintainer's PC. So the header, if it waits, is made to wait no more (the ListView then paints no window in its
        // WM_PRINTCLIENT), the list's paint is begun with its children not clipped out (BeginPaintWithChildren), and the
        // header is drawn into the buffer after the rows, where the header window stands - as it would draw itself
        // (WM_PRINTCLIENT to the header: its owner-drawn columns, DrawHeader).
        //
        // The header's place is always in the paint that takes the header's own paint away. The skeleton's sweep asks only
        // for what lies under the header (SkeletonWait, SkeletonArea), every frame of a Dashboard still loading: that paint
        // drew nothing outside that part, yet the header, if it waited too, was made to wait no more, and its place kept
        // whatever the window's surface held there - inside a composited pass, black.
        //
        // The children stay unclipped until the paint ends (EndPaintWithChildren), so the header's place drawn here reaches
        // the surface inside a composited pass too, and the header is made to wait again once the paint is over (OweHeader),
        // so it paints itself next (HeaderPaint). Its place is drawn where the header stands once the ListView has printed
        // the rows - laid out again first if its rows or its size changed meanwhile.
        private void PaintOwn(ref Message m)
        {
            IntPtr header = SendHeaderMessage(Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero);
            if (header != IntPtr.Zero && !IsWindowVisible(header)) header = IntPtr.Zero;
            Rectangle headerBox = header == IntPtr.Zero ? Rectangle.Empty : HeaderBounds;
            IntPtr paint = Marshal.AllocHGlobal(128);   // a PAINTSTRUCT is 72 bytes on x64
            IntPtr dc = IntPtr.Zero;
            ownPaintDepth++;
            try
            {
                // Zeroed first: a BeginPaint that fails leaves no device context in it for EndPaint to give back.
                for (int at = 0; at < 128; at += 8) Marshal.WriteInt64(paint, at, 0);
                long restore;
                dc = BeginPaintWithChildren(paint, headerBox, out restore);
                try
                {
                    // No device context (BeginPaint failed): Graphics.FromHdc would throw inside the list's WndProc. Nothing
                    // is drawn, validated or counted here; the paint is ended as it was begun, and the list paints as
                    // Windows has it paint (below).
                    if (dc != IntPtr.Zero)
                    {
                        if (header != IntPtr.Zero)
                        {
                            ValidateRect(header, IntPtr.Zero);
                            owedHeader = true;
                        }
                        Size size = ClientSize;
                        if (size.Width > 0 && size.Height > 0)
                            using (Graphics screen = Graphics.FromHdc(dc))
                            using (BufferedGraphics buffer = BufferedGraphicsManager.Current.Allocate(screen, new Rectangle(Point.Empty, size)))
                            {
                                Graphics g = buffer.Graphics;
                                g.FillRectangle(Soft.Fill(BackColor), 0, 0, size.Width, size.Height);
                                IntPtr into = g.GetHdc();
                                try
                                {
                                    SendHeaderMessage(Handle, WM_PRINTCLIENT, into, (IntPtr)PRF_CLIENT);
                                    if (!headerBox.IsEmpty)
                                    {
                                        Rectangle standing = HeaderBounds;
                                        if (!standing.IsEmpty) headerBox = standing;
                                        SetViewportOrgEx(into, headerBox.Left, headerBox.Top, IntPtr.Zero);
                                        try { SendHeaderMessage(header, WM_PRINTCLIENT, into, (IntPtr)PRF_CLIENT); }
                                        finally { SetViewportOrgEx(into, 0, 0, IntPtr.Zero); }
                                    }
                                }
                                finally { g.ReleaseHdc(into); }
                                PaintSkeleton(g);
                                buffer.Render(screen);
                            }
                        OwnPaints++;
                    }
                }
                finally { EndPaintWithChildren(paint, restore); }
            }
            finally
            {
                ownPaintDepth--;
                Marshal.FreeHGlobal(paint);
            }
            OweHeader();
            if (dc == IntPtr.Zero) base.WndProc(ref m);
            else m.Result = IntPtr.Zero;
        }

        /// The header made to wait again, to paint itself next, where the list's own paint made it wait no more.
        private void OweHeader()
        {
            if (!owedHeader || ownPaintDepth > 0) return;
            owedHeader = false;
            IntPtr header = IsHandleCreated ? SendHeaderMessage(Handle, LVM_GETHEADER, IntPtr.Zero, IntPtr.Zero) : IntPtr.Zero;
            if (header != IntPtr.Zero) InvalidateRect(header, IntPtr.Zero, false);
        }

        [DllImport("user32.dll", EntryPoint = "InvalidateRect")]
        private static extern bool InvalidateRect(IntPtr window, IntPtr rect, bool erase);

        [DllImport("user32.dll")]
        private static extern bool InvalidateRect(IntPtr window, ref HeaderRect rect, bool erase);

        private const long WS_CLIPCHILDREN = 0x02000000;

        [DllImport("user32.dll", EntryPoint = "SetWindowLongPtrW")]
        private static extern IntPtr SetWindowLongPtr(IntPtr window, int index, IntPtr value);

        [DllImport("user32.dll")]
        private static extern bool ValidateRect(IntPtr window, IntPtr rect);

        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);

        [DllImport("gdi32.dll")]
        private static extern bool SetViewportOrgEx(IntPtr dc, int x, int y, IntPtr previous);

        // BeginPaint with the list's children (its header) inside what the paint may draw: WS_CLIPCHILDREN taken off for the
        // call, which is when the paint's region is worked out, and kept off until the paint ends (EndPaintWithChildren;
        // `restore` is the style to put back, 0 for none): put back as soon as the paint had begun, the header's place it
        // drew reached the surface black in about 1 of 3 composited passes of a page switch. `header`, the header's place, is
        // added to what the paint is asked for first, so the paint that takes the header's own paint away (PaintOwn) always
        // draws its place - whatever part of the list the paint was asked for.
        private IntPtr BeginPaintWithChildren(IntPtr paint, Rectangle header, out long restore)
        {
            long style = GetWindowLongPtr(Handle, -16).ToInt64();
            bool clipping = (style & WS_CLIPCHILDREN) != 0;
            restore = clipping ? style : 0;
            if (clipping) SetWindowLongPtr(Handle, -16, new IntPtr(style & ~WS_CLIPCHILDREN));
            if (!header.IsEmpty)
            {
                var place = new HeaderRect { Left = header.Left, Top = header.Top, Right = header.Right, Bottom = header.Bottom };
                InvalidateRect(Handle, ref place, false);
            }
            return BeginPaint(Handle, paint);
        }

        // EndPaint, and the list's children clipped out of its paints again (BeginPaintWithChildren).
        private void EndPaintWithChildren(IntPtr paint, long restore)
        {
            try { EndPaint(Handle, paint); }
            finally { if (restore != 0) SetWindowLongPtr(Handle, -16, new IntPtr(restore)); }
        }

        protected override void WndProc(ref Message m)
        {
            messageDepth++;
            try
            {
                if (m.Msg == WM_PAINT && m.WParam == IntPtr.Zero && PaintsItself) PaintOwn(ref m);
                // Its ground is the paint's own (PaintOwn): erased here first, it would be put into the pass on its own.
                else if (m.Msg == WM_ERASEBKGND && PaintsItself) m.Result = (IntPtr)1;
                else base.WndProc(ref m);
            }
            finally { messageDepth--; }
            if (m.Msg == WM_SIZE) resizedWithin = true;
            if (messageDepth == 0 && resizedWithin)
            {
                resizedWithin = false;
                DropKeptBar();
            }
            if (ScrollChanged != null && (m.Msg == WM_PAINT || m.Msg == WM_VSCROLL || m.Msg == WM_HSCROLL ||
                                          m.Msg == WM_MOUSEWHEEL || m.Msg == WM_MOUSEHWHEEL ||
                                          m.Msg == WM_KEYDOWN || m.Msg == WM_SIZE || m.Msg == WM_STYLECHANGED))
                ScrollChanged(this, EventArgs.Empty);
        }
    }

    /// The strip a SoftListHost shows its list through: exactly as wide as the list's rows and as tall
    /// as the rows it shows, so the list's own scroll bars, beside and below them, are outside it.
    internal sealed class ListClip : Panel
    {
        internal ListClip()
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer | ControlStyles.UserPaint, true);
            TabStop = false;
        }
    }

    /// A list with the soft scroll bar in place of its own.
    ///
    /// The list stays a whole native ListView - its keyboard selection, its wheel, its header, its
    /// owner-drawn rows and what a screen reader is told are all Windows' - and it keeps its own scroll
    /// bar. The host only hides that bar: the list stands in a ListClip exactly as wide as its rows, and
    /// is itself wider by the bar, so the bar lies outside the clip, where a child window is never drawn.
    /// Its rows' width, and so every column (SettingsForm.FitColumns), is what it always was. While it
    /// has more rows than show, the clip is narrower by the gutter, and the host draws the soft bar
    /// there from the list's own scroll position (GetScrollInfo, in rows). Dragging, paging and the
    /// wheel over the bar are sent to the list as the scrolling it already understands (LVM_SCROLL,
    /// WM_VSCROLL), and the bar follows whatever the list does itself (SoftList.ScrollChanged).
    ///
    /// The same across its bottom (v0.6.5): Windows' own horizontal bar showed white on a dark card when
    /// the columns were a little wider than the list. The window makes the columns fit the list at every
    /// ordinary size (SettingsForm.FitColumns), so a list overflows sideways only in a window narrower
    /// than they can shrink to. Then, and only then, the list is taller than the clip by its own
    /// horizontal bar, which lies under the clip unseen, the clip is shorter by the gutter, and the host
    /// draws the soft bar lying along the bottom (AcrossBar) from the list's horizontal scroll position,
    /// in pixels, scrolling it with LVM_SCROLL and WM_HSCROLL.
    internal sealed class SoftListHost : Panel, ISoftScroller
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct ScrollInfo
        {
            public int Size, Mask, Min, Max, Page, Position, TrackPosition;
        }

        [DllImport("user32.dll")]
        private static extern bool GetScrollInfo(IntPtr window, int bar, ref ScrollInfo info);

        [DllImport("user32.dll")]
        private static extern int GetWindowLong(IntPtr window, int index);

        [DllImport("user32.dll")]
        private static extern IntPtr SendMessage(IntPtr window, int message, IntPtr wParam, IntPtr lParam);

        private const int SB_HORZ = 0;
        private const int SB_VERT = 1;
        private const int SIF_ALL = 0x17;
        private const int GWL_STYLE = -16;
        private const int WS_HSCROLL = 0x00100000;
        private const int WS_VSCROLL = 0x00200000;
        private const int WM_HSCROLL = 0x0114;
        private const int WM_VSCROLL = 0x0115;
        private const int SB_PAGEUP = 2;
        private const int SB_PAGEDOWN = 3;
        private const int SB_PAGELEFT = 2;
        private const int SB_PAGERIGHT = 3;
        private const int LVM_SCROLL = 0x1014;

        internal readonly ListView List;
        private readonly ListClip clip = new ListClip();
        private readonly SoftScrollBar bar, acrossBar;
        private readonly Sideways sideways;
        private ScrollInfo scroll, sideScroll;
        private bool native, nativeAcross, queued;
        // v0.6.20: whether a mirrored list wider than it is has been scrolled to its first column, at the right
        // (StartAtFirstColumn); let go when its columns fit again.
        private bool startedRight;

        internal SoftListHost(ListView list)
        {
            SetStyle(ControlStyles.AllPaintingInWmPaint | ControlStyles.OptimizedDoubleBuffer |
                     ControlStyles.UserPaint | ControlStyles.ResizeRedraw, true);
            List = list;
            // Before anything is added: adding lays the host out, and laying out places the bars.
            bar = new SoftScrollBar(this, this);
            sideways = new Sideways(this);
            acrossBar = new SoftScrollBar(this, sideways, true);
            BackColor = list.BackColor;
            clip.BackColor = list.BackColor;
            list.Dock = DockStyle.None;
            list.Margin = new Padding(0);
            // v0.6.20: never mirrored by Windows, in a mirrored window too: Windows would move its own bar to the left, where
            // the clip shows it. Its columns go the other way instead (MirrorColumns), and its rows are drawn mirrored.
            list.RightToLeft = RightToLeft.No;
            clip.Controls.Add(list);
            Controls.Add(clip);
            var soft = list as SoftList;
            if (soft != null) soft.ScrollChanged += delegate { Changed(); };
            list.HandleCreated += delegate { Changed(); };
        }

        internal SoftScrollBar Bar { get { return bar; } }

        /// The soft bar along the bottom, scrolling the list sideways; its Track is empty while the
        /// columns fit.
        internal SoftScrollBar AcrossBar { get { return acrossBar; } }

        /// Whether the list has more rows than show, so the soft bar is showing.
        internal bool Overflowing { get { return native; } }

        /// Whether the list's columns are wider than it is, so the soft bar along its bottom is showing
        /// - and Windows' own horizontal bar is on, under the clip. Read from the list's style once the
        /// window has had its messages; LayoutAudit, which never pumps them, compares the columns with
        /// the list's width instead (SettingsForm.AuditList).
        internal bool OverflowingAcross { get { return nativeAcross; } }

        internal ListClip Clip { get { return clip; } }

        // The list's horizontal scroll position as last read.
        private ScrollInfo Side { get { return sideScroll; } }

        /// The list's sideways scrolling as the soft bar reads it: in pixels, as Windows keeps it for a
        /// list of details.
        private sealed class Sideways : ISoftScroller
        {
            private readonly SoftListHost host;

            internal Sideways(SoftListHost host) { this.host = host; }

            public int Extent { get { ScrollInfo info = host.Side; return Math.Max(0, info.Max - info.Min + 1); } }
            public int Viewport { get { return Math.Max(1, host.Side.Page); } }
            public int Offset { get { ScrollInfo info = host.Side; return Math.Max(0, info.Position - info.Min); } }

            public void ScrollTo(int target)
            {
                ListView list = host.List;
                if (!list.IsHandleCreated) return;
                host.Read();
                target = Math.Max(0, Math.Min(Math.Max(0, Extent - Viewport), target));
                int by = target - Offset;
                if (by == 0) return;
                SendMessage(list.Handle, LVM_SCROLL, new IntPtr(by), IntPtr.Zero);
                host.Sync();
            }

            public void Page(int direction)
            {
                ListView list = host.List;
                if (!list.IsHandleCreated) return;
                SendMessage(list.Handle, WM_HSCROLL, new IntPtr(direction < 0 ? SB_PAGELEFT : SB_PAGERIGHT), IntPtr.Zero);
                host.Sync();
            }
        }

        int ISoftScroller.Extent { get { return Math.Max(0, scroll.Max - scroll.Min + 1); } }
        int ISoftScroller.Viewport { get { return Math.Max(1, scroll.Page); } }
        int ISoftScroller.Offset { get { return Math.Max(0, scroll.Position - scroll.Min); } }

        void ISoftScroller.ScrollTo(int target)
        {
            if (!List.IsHandleCreated || List.Items.Count == 0) return;
            Read();
            var self = (ISoftScroller)this;
            target = Math.Max(0, Math.Min(Math.Max(0, self.Extent - self.Viewport), target));
            int rows = target - self.Offset, row = List.GetItemRect(0).Height;
            if (rows == 0 || row <= 0) return;
            SendMessage(List.Handle, LVM_SCROLL, IntPtr.Zero, new IntPtr(rows * row));
            Sync();
        }

        void ISoftScroller.Page(int direction)
        {
            if (!List.IsHandleCreated) return;
            SendMessage(List.Handle, WM_VSCROLL, new IntPtr(direction < 0 ? SB_PAGEUP : SB_PAGEDOWN), IntPtr.Zero);
            Sync();
        }

        private bool NativeBar
        {
            get { return List.IsHandleCreated && (GetWindowLong(List.Handle, GWL_STYLE) & WS_VSCROLL) != 0; }
        }

        private bool NativeAcross
        {
            get { return List.IsHandleCreated && (GetWindowLong(List.Handle, GWL_STYLE) & WS_HSCROLL) != 0; }
        }

        private void Read()
        {
            scroll = ReadBar(SB_VERT);
            sideScroll = ReadBar(SB_HORZ);
        }

        private ScrollInfo ReadBar(int which)
        {
            var info = new ScrollInfo();
            info.Size = Marshal.SizeOf(typeof(ScrollInfo));
            info.Mask = SIF_ALL;
            if (List.IsHandleCreated && GetScrollInfo(List.Handle, which, ref info)) return info;
            return new ScrollInfo();
        }

        /// Whether the list's columns stand in the other order, the first at the right: in a mirrored window (Mirror).
        internal bool ColumnsMirrored
        {
            get
            {
                int count = List.Columns.Count;
                // One column, or none, has no other order: it is the same either way.
                return count <= 1 || List.Columns[0].DisplayIndex == count - 1;
            }
        }

        /// The list's columns in the order its window reads: the first at the left, or in a mirrored window at the right
        /// (v0.6.20). The order they are declared and filled in, and every width, stay as they are.
        internal void MirrorColumns()
        {
            bool mirrored = Mirror.Of(this);
            int count = List.Columns.Count;
            for (int i = 0; i < count; i++)
            {
                int wanted = mirrored ? count - 1 - i : i;
                if (List.Columns[i].DisplayIndex != wanted) List.Columns[i].DisplayIndex = wanted;
            }
        }

        protected override void OnLayout(LayoutEventArgs levent)
        {
            base.OnLayout(levent);
            if (Mirror.Of(this) || List.Columns.Count > 1 && ColumnsMirrored) MirrorColumns();
            // The list's own bars are read again once it has its size. Given its size, the list fits its columns to it
            // (SettingsForm.FitColumns, on its ClientSizeChanged) and its bar across the bottom goes - the columns of a page
            // built in a switch are wider than the list until then - but the soft bar along the bottom had been placed from
            // what was read before, and the first paint of the page showed its empty well under the rows for a frame, until
            // the list's own change came round (Changed, Sync). Laid out once more when they moved.
            for (int placed = 0; placed < 2; placed++)
            {
                native = NativeBar;
                nativeAcross = NativeAcross;
                int rows = Math.Max(0, Width - (native ? SoftBar.Gutter : 0));
                // v0.6.20: mirrored, the soft bar stands at the left and the rows start past its gutter (Mirror). The list
                // itself is not mirrored by Windows - its own bar would move to the left, into the clip - and its columns are
                // put in the other order by the window instead (SettingsForm.MirrorColumns).
                bool mirrored = Mirror.Of(this);
                int tall = Math.Max(0, Height - (nativeAcross ? SoftBar.Gutter : 0));
                // The list's own bar is as wide as the list is wider than its rows; before it has one,
                // Windows' measure of a scroll bar. The same below, for its bar across the bottom.
                int beside = native ? Math.Max(0, List.Width - List.ClientSize.Width) : 0;
                if (native && beside == 0) beside = SystemInformation.VerticalScrollBarWidth;
                int below = nativeAcross ? Math.Max(0, List.Height - List.ClientSize.Height) : 0;
                if (nativeAcross && below == 0) below = SystemInformation.HorizontalScrollBarHeight;
                clip.SetBounds(mirrored ? Width - rows : 0, 0, rows, tall);
                if (List.Width != rows + beside || List.Height != tall + below) FromFirstPixel();
                List.SetBounds(0, 0, rows + beside, tall + below);
                Read();
                bar.Track = native ? TrackBounds() : Rectangle.Empty;
                acrossBar.Track = nativeAcross ? AcrossBounds() : Rectangle.Empty;
                StartAtFirstColumn();
                if (NativeBar == native && NativeAcross == nativeAcross) break;
                Invalidate();
            }
        }

        /// v0.6.20 (the final's live acceptance, A5): a list scrolled sideways is scrolled back to its left edge before it
        /// takes another size. Its columns are fitted to its new width as it takes it (SettingsForm.FitColumns, on the
        /// list's ClientSizeChanged, inside Windows' own handling of the size), and a list that had been scrolled sideways
        /// and whose columns then fitted kept its headings and rows as far right as it had been scrolled, with no bar left
        /// to scroll them back: Windows had taken the scroll back twice. A mirrored list is scrolled to its first column
        /// whenever its columns are wider than it is (StartAtFirstColumn) - and History, built while the window had not
        /// yet given it its room (133 px wide, no row tall), was scrolled 107 px to the right before it took its full
        /// width: in Arabic and Hebrew it showed its End column alone, at its right, and every other column past its edge,
        /// headings and rows blank. Left to right the same followed a sideways scroll and a wider window. Mirrored, a list
        /// still wider than its columns once it has its size starts at its first column again.
        private void FromFirstPixel()
        {
            if (!List.IsHandleCreated || !NativeAcross) return;
            Read();
            int at = sideScroll.Position - sideScroll.Min;
            if (at > 0) SendMessage(List.Handle, LVM_SCROLL, new IntPtr(-at), IntPtr.Zero);
            startedRight = false;
        }

        /// Whether the list now shows its first column: at the left, scrolled not at all, or at the right where it stands
        /// mirrored, scrolled sideways as far as it goes. True for a list whose columns fit.
        internal bool AtFirstColumn
        {
            get
            {
                Read();
                int range = Math.Max(0, sideScroll.Max - sideScroll.Min + 1 - Math.Max(1, sideScroll.Page));
                int at = Math.Max(0, sideScroll.Position - sideScroll.Min);
                // Left to right the first column is at the left: scrolled not at all.
                return !nativeAcross || range == 0 || (ColumnsMirrored && List.Columns.Count > 1 ? at >= range : at == 0);
            }
        }

        /// v0.6.20: a mirrored list whose columns are wider than it is - in a window narrower than they shrink to - starts
        /// scrolled to its first column, which stands at the right of its columns (MirrorColumns), as a list left to right
        /// starts at its first column at the left. Once each time its columns stop fitting; the person scrolls it after that.
        private void StartAtFirstColumn()
        {
            if (!nativeAcross)
            {
                startedRight = false;
                return;
            }
            if (startedRight || !Mirror.Of(this) || !List.IsHandleCreated) return;
            startedRight = true;
            Read();
            int range = Math.Max(0, sideScroll.Max - sideScroll.Min + 1 - Math.Max(1, sideScroll.Page));
            int by = range - Math.Max(0, sideScroll.Position - sideScroll.Min);
            if (by > 0) SendMessage(List.Handle, LVM_SCROLL, new IntPtr(by), IntPtr.Zero);
            Read();
            acrossBar.Track = AcrossBounds();
        }

        // Beside the rows: from under the column headings to the bottom, or to the bar along it.
        private Rectangle TrackBounds()
        {
            int margin = Soft.Px(SoftBar.TrackMargin);
            int top = List.Items.Count > 0 && List.View == View.Details ? Math.Max(0, List.GetItemRect(List.TopItem != null ? List.TopItem.Index : 0).Top) : 0;
            int bottom = Height - (nativeAcross ? SoftBar.Gutter : 0);
            return Mirror.Box(Mirror.Of(this), Width,
                              new Rectangle(Width - margin - Soft.Px(SoftBar.TrackWidth), top + margin, Soft.Px(SoftBar.TrackWidth),
                                            Math.Max(0, bottom - top - 2 * margin)));
        }

        // Along the bottom, under the rows: from the left edge to the bar beside them, if that shows.
        private Rectangle AcrossBounds()
        {
            int margin = Soft.Px(SoftBar.TrackMargin);
            int right = Width - (native ? SoftBar.Gutter : 0);
            return Mirror.Box(Mirror.Of(this), Width,
                              new Rectangle(margin, Height - margin - Soft.Px(SoftBar.TrackWidth), Math.Max(0, right - 2 * margin),
                                            Soft.Px(SoftBar.TrackWidth)));
        }

        // Called from inside the list's own messages, so what it changes waits until they are done.
        private void Changed()
        {
            if (queued || !IsHandleCreated) return;
            queued = true;
            BeginInvoke(new MethodInvoker(delegate { queued = false; Sync(); }));
        }

        /// Brings the soft bar in step with the list: laid out again when the list's own bar came or went,
        /// painted again when its position or length changed.
        internal void Sync()
        {
            if (IsDisposed || !List.IsHandleCreated) return;
            if (NativeBar != native || NativeAcross != nativeAcross)
            {
                PerformLayout();
                Invalidate();
                return;
            }
            ScrollInfo before = scroll, sideBefore = sideScroll;
            Read();
            Rectangle track = native ? TrackBounds() : Rectangle.Empty;
            if (before.Position != scroll.Position || before.Max != scroll.Max || before.Page != scroll.Page || track != bar.Track)
            {
                bar.Track = track;
                bar.Invalidate();
            }
            Rectangle across = nativeAcross ? AcrossBounds() : Rectangle.Empty;
            if (sideBefore.Position != sideScroll.Position || sideBefore.Max != sideScroll.Max ||
                sideBefore.Page != sideScroll.Page || across != acrossBar.Track)
            {
                acrossBar.Track = across;
                acrossBar.Invalidate();
            }
        }

        protected override void OnMouseWheel(MouseEventArgs e)
        {
            base.OnMouseWheel(e);
            if (!native) return;
            var self = (ISoftScroller)this;
            int rows = SoftBar.WheelStep(e.Delta, SystemInformation.MouseWheelScrollLines, 1, self.Viewport);
            if (rows != 0) self.ScrollTo(self.Offset + rows);
            var handled = e as HandledMouseEventArgs;
            if (handled != null) handled.Handled = true;
        }

        protected override void OnPaintBackground(PaintEventArgs e)
        {
            using (var brush = new SolidBrush(BackColor)) e.Graphics.FillRectangle(brush, e.ClipRectangle);
            if (native) bar.Paint(e.Graphics);
            if (nativeAcross) acrossBar.Paint(e.Graphics);
        }

        /// The gutters the soft bars run in, painted again over a picture of the window: DrawToBitmap draws the list
        /// whole, its own scroll bars with it, past the clip that hides them on screen, and so over the soft bar beside
        /// them (WindowRender.RenderPicture; the Advanced features pictures of v0.6.19-beta.4, the owner 2026-10-26).
        internal void PaintGutters(Graphics g)
        {
            using (var brush = new SolidBrush(BackColor))
            {
                if (native) g.FillRectangle(brush, Mirror.X(Mirror.Of(this), Width, Width - SoftBar.Gutter, SoftBar.Gutter), 0,
                                            SoftBar.Gutter, Height);
                if (nativeAcross) g.FillRectangle(brush, 0, Height - SoftBar.Gutter, Width, SoftBar.Gutter);
            }
            if (native) bar.Paint(g);
            if (nativeAcross) acrossBar.Paint(g);
        }
    }
}
