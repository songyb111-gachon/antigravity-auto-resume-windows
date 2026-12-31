//! The parts every window of this product is drawn with (v0.6.29, WINDOW-DESIGN.md 3.1; seat winbase, step W0b).
//!
//! No `unsafe` and no Windows call: what draws, lays out words and holds the device is car-platform's `ui`
//! ([`car_platform::ui`]), and this crate hands it colours, shapes and places. **Nothing here reads the machine.** The
//! time, the theme, the system colours, the design, the day, the language and the text size all come from the caller,
//! so a picture, a test and a window are drawn by the same code from the same values.
//!
//! | here | what | the C# it follows |
//! |---|---|---|
//! | [`theme`] | the colours, corners, shadows and letter sizes of a design in light, dark or high contrast | SoftTheme.cs (`Palette`, `Tokens`, `TextScale`), SurfaceTheme.cs, SurfaceFonts.cs |
//! | [`measure`] | how large a text is: asked of DirectWrite, or answered from a recorded table | |
//! | [`paint`] | bodies, edges, rings, wells and bars; [`paint::shape`] the squircle, [`paint::depth`] the shadows | SoftShape.cs, SurfaceShape.cs, SoftDepth.cs, SoftTheme.cs (`Soft`) |
//! | [`layout`] | rows, columns, wraps, grids and pages, said in Start and End only | SoftLayout.cs, SoftMirror.cs |
//! | [`scroll`] | the bar, its pill, how far a wheel goes, the glide | SoftLayout.cs (`SoftBar`, `SoftScrollBar`) |
//! | [`clock`] | the one animation clock | SoftTheme.cs (`Motion`, `Transition`), Marks.cs |
//! | [`controls`] | the controls: what is pressed, turned, chosen, set or only read | SoftTheme.cs, SoftFields.cs, InstallerWindow.cs |
//! | [`light`] | the status light and its breath | Marks.cs (`HaloDot`) |
//! | [`access`] | what a screen reader is told of a tree, and what it may ask of it | SurfaceAccess.cs, each control's `AccessibleObject` |
//! | [`audit`] | what is wrong with a page as it stands, and two pictures laid over each other | WindowAudit.cs |
//! | [`render_job`] | the jobs the picture generators give a program, answered with their own files | WindowRender.cs, SurfaceRender.cs, SurfaceRenderServe.cs |
//! | [`tree`] | the retained tree: what is where, and what has to be drawn again | |
//!
//! Lengths are DIPs. Each layout pass sets its measure's scale before asking about words. The boxes are mirrored
//! once in whole device pixels for right-to-left reading. Like the C# window, we redraw each shape at its new place,
//! preserving the direction of light and the way an edge is anti-aliased.
//!
//! # What the seats after this one plug in
//!
//! * **Chrome and frame (W0a, W1d).** A window owns one [`tree::Tree`], one [`paint::Skin`], one
//!   [`clock::Clock`], one `Typesetter` and one `Canvas`. A turn of its loop is: set [`clock::Clock::tick`], hand
//!   messages to controls, [`tree::Tree::arrange`], [`tree::Tree::settle`], `Canvas::draw` with
//!   [`tree::Tree::take_dirty`] and [`tree::Tree::paint`], then sleep as [`clock::Clock::take_pace`] says: until a
//!   message, for a time, or until `Canvas::ready`. A pane whose `Canvas` says it is covered draws nothing. On hide:
//!   `Canvas::release`, `Typesetter::forget`, `Skin::forget`. A caption button is a widget like any other; the part of
//!   the window that drags it is a node's rectangle ([`tree::Tree::rect`]).
//! * **Dialogs (W1d).** A dialog is another window with a tree of its own. This crate opens none.
//! * **Access tree (W0e, done).** [`tree::Widget::name`] is the words as they were given (no joiner of ours is ever in
//!   them). A control says what it is, does and holds in [`tree::Widget::said`]; [`access`] reads that from the walk that
//!   draws. The window keeps an [`access::Access`] and hands it WM_GETOBJECT, a changed tree and its wake message.
//! * **Render jobs (W0c, done).** A window answers a window job by being a [`render_job::window::Window`] (build the
//!   page from the job's replies, put it in a frame's state), a surface of the notification area a host job by being a
//!   [`render_job::host::Surfaces`]. Neither opens a window. [`audit::audit`] says what is wrong with a page as it stands,
//!   from [`tree::Tree::walk`]: a widget that draws words says what in ([`tree::Widget::ink`]) and on what
//!   ([`tree::Widget::ground`]). [`audit::compare`] lays the page's picture over the C# window's of the same job; that is
//!   the gate of every page.
//! * **Controls (W1b, W1c).** A control is a [`tree::Widget`]; its look in between two states is a [`clock::Glide`],
//!   its body [`paint::Skin::body`]. SoftPin (a control kept at a card's bottom end) is a column whose middle grows.
//! * **Special days (W2f).** [`theme::Theme::day`] says which day it is, and that none is drawn in high contrast; the
//!   scenes and specks are car-brand's.

#![forbid(unsafe_code)]

pub mod access;
pub mod audit;
pub mod callout;
pub mod chrome;
pub mod clock;
pub mod combo;
pub mod controls;
pub mod days;
pub mod dialog;
pub mod edit;
pub mod layout;
pub mod light;
pub mod list;
pub mod measure;
pub mod menu;
pub mod paint;
pub mod render_job;
pub mod scroll;
pub mod skeleton;
pub mod still;
pub mod theme;
pub mod tip;
pub mod tree;
