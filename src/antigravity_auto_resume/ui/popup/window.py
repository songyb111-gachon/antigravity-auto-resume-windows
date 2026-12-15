"""The window itself: its class and the life of one popup.

Everything Windows says arrives here - through its messages, which messages.py handles for it -
and leaves as a decision made in the modules beside this one. This is the only part of the popup
that could be called stateful.
"""
from __future__ import annotations

from ctypes import wintypes as W
import ctypes as C
import itertools
import math
import os
import threading
import time
from ... import brand
from ...win.dll import WNDCLASSW, WNDPROC
from .layout import WIDTH
from .menuplan import menu_numbered
from .messages import PopupMessages, REFRESH_TICKS  # noqa: F401
from .model import PopupModel, select_action
from .motion import GLIDE_FRAME_MS, animates, glide_amount, halo, next_glides, scene_ms
from .placement import focus_order, place
from .renderer import Renderer
from .layers import PopupCard
from ...win import textsize
from . import access
from . import theme as look                # the questions below are asked through it
from .theme import adopt_settings, design_setting, effective_theme, theme_setting
from .win32 import (MF_CHECKED,
                    MF_GRAYED,
                    MF_POPUP,
                    MF_SEPARATOR,
                    MF_STRING,
                    TPM_LAYOUTRTL,
                    TPM_NONOTIFY,
                    TPM_RETURNCMD,
                    TPM_RIGHTALIGN,
                    TPM_RIGHTBUTTON,
                    CS_DROPSHADOW,
                    HWND_TOPMOST,
                    IDC_ARROW,
                    MONITORINFO,
                    MONITOR_DEFAULTTONEAREST,
                    SWP_NOACTIVATE,
                    SW_HIDE,
                    SW_SHOW,
                    SW_SHOWNOACTIVATE,
                    TIMER_FIRST,
                    TIMER_FRAME,
                    TIMER_TICK,
                    WM_POPUP_RESULT,
                    WM_POPUP_STRINGS,
                    WS_EX_LAYERED,
                    WS_EX_TOOLWINDOW,
                    WS_EX_TOPMOST,
                    WS_POPUP,
                    _PerMonitorDpi,
                    _declare,
                    _dll)
from .words import locale_of, say, vocabulary


FRAME_MS = 33                # about thirty frames a second, and only while something moves
FIRST_READ_WAIT_MS = 300     # the first opening waits this long for real numbers at most
# Every popup whose window exists: its window procedure is a callback of this object, which may not be collected
# while Windows can still call it - a popup dropped without destroy() would fault the next message (v0.6.23).
_LIVING = set()


# ------------------------------------------------------------------------------ the window
class Popup(PopupMessages, PopupCard):
    """The window itself. Created, shown, hidden and destroyed on the icon's thread only;
    `set_strings` is the one method another thread may call."""

    # The design in effect, Soft until the window first reads one. On the class, as v0.6.10's motion gates had
    # it, so a frame drawn before anything was read - or by a Popup made without __init__ - is Soft's.
    _design = brand.DEFAULT_DESIGN
    days = False
    # Windows' text size last read, and the size fitted to the screen from it (v0.6.11): the usual size, and
    # not yet fitted, until the window reads one - on the class for the same reason.
    _text = 1.0
    _fit = None
    # The drawn row menu's maker and the menu (v0.6.20): none - Windows' own menu - for a Popup made without __init__.
    make_menu = _row_menu = None
    # Battery saver and a locked session (v0.6.23): nobody to ask, and nothing held, for a Popup made without __init__.
    held, _still = None, False
    # Nothing on its way in, no face changing and no frame timer (v0.6.23), for a Popup made without __init__.
    _opening = _faces = _frame_ms = _home = _face_states = None
    _below, _layered = 0, False
    # v0.6.24: the window is the card (layers.py) - its two layers, whether it is the card (False: the plain window it
    # falls back to), how opaque the opening has it, whether a picture is owed, and which rows the last frame drew.
    _layers, _card, _alpha, _owed, _rows = None, False, 255, False, None

    def __init__(self, *, control=None, source=None, strings=None, on_dashboard=None, log=None,
                 anchor=None, theme_menu=None, make_menu=None, days=False, held=None):
        self.days, self.model = days, PopupModel(strings)
        self.locale = locale_of(strings)
        self.control = control
        self.source = source
        self.on_dashboard = on_dashboard
        self.log = log or (lambda *unused: None)
        self.anchor = anchor
        # v0.6.11: asks Windows to draw this process's menus in the popup's own light or dark, as the
        # icon's menu is drawn (ui/tray/menu.py); None where nothing can be asked.
        self.theme_menu = theme_menu
        # v0.6.20: makes the drawn menu (menuwindow.Menu) a row's menu opens in, as the icon's does; None where there is
        # none, and then - and once the drawn one broke (False) - a row's menu is Windows' own.
        self.make_menu = make_menu
        self._row_menu = None
        # v0.6.23 (standard H13): what else holds its motion - battery saver, a locked or disconnected session - as the icon
        # reads it for itself (ui/tray/motion.py icon_motion_allowed); nothing where nobody says.
        self.held = held
        self.hwnd = None
        self.visible = False
        self._proc = None
        self._class = None
        self._renderer = None
        self._rounded = False
        self._pending_show = None
        self.hidden_at = None
        self._double_click_at = None
        self._key_at = None
        self._painted_plan = None
        self.hover = self.pressed = self.focus = None
        self.keyboard = False
        self.dpi = 96
        self._vm = None
        self._plan = None
        self._screen = None
        self._lock = threading.Lock()
        self._results = {}
        self._sequence = itertools.count(1)
        self._reading = False
        self._read_again = False
        self._ticks = 0
        self._frame_running = False
        self._state = None
        self._state_since = time.monotonic()
        self._reduced = False            # a stopper: Reduce motion, Windows' animation setting, High Contrast
        self._contrast = False
        self._apps_light = None          # Windows' app mode when last asked: True, False or None
        self._text = 1.0                 # Windows' text size when last asked (v0.6.11): 1 to 2.25
        self._fit = None                 # the size drawn at, fitted to the screen once per opening (_fitting)
        self._theme = "light"            # the theme in effect: the setting, resolved against that mode
        self._framed_dark = None         # what DWM was last told about the window's frame
        self._tracking = False
        self._strings = None
        self._static_dirty = True        # anything but the halo changed since the last frame
        self._origin = None
        self._switches = None            # {target: checked} as last laid out while on screen
        self._glides = {}                # {target: (started_ms, from, to)}: switches on the move
        # v0.6.23: buttons whose face is changing, {target: (started_ms, (fill, edge) it left from, length_ms)}, and the
        # state each was last drawn in; the opening's (started_ms, rise) while it fades in; where it opens to, and how far
        # below that it stands now; whether it is layered for the fade.
        self._faces, self._face_states, self._opening = {}, None, None
        self._home, self._below, self._layered = None, 0, False
        # v0.6.11: what a screen reader is handed (access.py), made the first time one asks and kept for as long
        # as this popup lives; and what it was last told is on screen, for the events a change raises.
        self._access = None
        self._spoken = []

    # ------------------------------------------------------------------ lifecycle
    def create(self):
        _declare()
        user32, kernel32 = _dll("user32"), _dll("kernel32")
        instance = kernel32.GetModuleHandleW(None)
        self._proc = WNDPROC(self._wndproc)
        _LIVING.add(self)
        klass = WNDCLASSW()
        # v0.6.24: no class shadow - the card's own lies on the desktop (layers.py); a plain window keeps it.
        klass.style = 0 if self._can_be_card() else CS_DROPSHADOW
        klass.lpfnWndProc = self._proc
        klass.hInstance = instance
        klass.hCursor = user32.LoadCursorW(None, C.c_void_p(IDC_ARROW))
        self._class = "AntigravityAutoResumePopup-%d-%d" % (os.getpid(), id(self))
        klass.lpszClassName = self._class
        if not user32.RegisterClassW(C.byref(klass)):
            self._class = None
            raise OSError("RegisterClassW")
        try:
            with _PerMonitorDpi():
                owner = self._make_layers(instance) if klass.style == 0 else None
                style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | (WS_EX_LAYERED if owner else 0)
                self.hwnd = user32.CreateWindowExW(style, self._class, say(self.model.strings, "tray.title"), WS_POPUP,
                                                   0, 0, WIDTH, 120, owner, None, instance, None)
            if not self.hwnd:
                raise OSError("CreateWindowExW")
            self._renderer = Renderer()
            self._card = self._renderer.lone = owner is not None
            if not self._card:
                if klass.style == 0:
                    self._class_shadow()         # no card after all: the plain window, its class shadow too
                self._round_corners()
            getter = getattr(user32, "GetDpiForWindow", None)
            self.dpi = (getter(self.hwnd) if getter is not None else 0) or 96
        except Exception:
            self.destroy()
            raise

    def destroy(self):
        user32 = _dll("user32")
        menu, self._row_menu = self._row_menu, None
        if menu:
            try:
                menu.destroy()
            except Exception as exc:
                self.log("tray popup menu cleanup failed (%s)" % type(exc).__name__)
        access.disconnect(self)
        hwnd, self.hwnd = self.hwnd, None
        self.visible = False
        if hwnd:
            for timer in (TIMER_TICK, TIMER_FRAME, TIMER_FIRST):
                user32.KillTimer(hwnd, timer)
            user32.DestroyWindow(hwnd)
        layers, self._layers, self._card = self._layers, None, False
        if layers is not None:
            layers.close()                       # the shadow window, which owned the card's: after it
        _LIVING.discard(self)
        self._frame_running = False
        self._opening, self._layered = None, False
        if self._renderer is not None:
            self._renderer.close()
            self._renderer = None
        self._plan = self._vm = None
        self._static_dirty = True
        self._framed_dark = None
        self._switches, self._glides = None, {}
        if self._class:
            user32.UnregisterClassW(self._class, _dll("kernel32").GetModuleHandleW(None))
            self._class = None

    def set_strings(self, strings):
        """Adopt a new vocabulary. Safe from any thread: applied on the next frame."""
        with self._lock:
            self._strings = dict(strings or {})
        hwnd = self.hwnd
        if hwnd:
            _dll("user32").PostMessageW(hwnd, WM_POPUP_STRINGS, 0, 0)

    def attention(self) -> bool:
        return self.model.attention()

    # ---------------------------------------------------------------- the icon asks
    def on_select(self, keyboard=False):
        now = time.monotonic()
        choice = select_action(self.visible or self._pending_show is not None, now,
                               hidden_at=self.hidden_at, double_click_at=self._double_click_at,
                               previous_key_at=self._key_at, keyboard=keyboard)
        if keyboard:
            self._key_at = now
        if choice == "show":
            self.show(keyboard=keyboard)
        elif choice == "hide":
            self.hide()

    def on_double_click(self):
        self._double_click_at = time.monotonic()
        if not self.visible and self._pending_show is None:
            self.show()

    def show(self, keyboard=False, activate=True, origin=None):
        if self.hwnd is None:
            self.create()
        self.keyboard = keyboard
        self.hover = self.pressed = None
        self.focus = None
        self._read_look()
        self._request_read()
        if self.model.rows is None and self.model.status is None and self.control is not None:
            self._pending_show = (activate, origin)
            _dll("user32").SetTimer(self.hwnd, TIMER_FIRST, FIRST_READ_WAIT_MS, None)
            return
        self._present(activate, origin)

    def hide(self):
        self._pending_show = None
        if self._row_menu:
            self._row_menu.close()
        hwnd = self.hwnd
        if not hwnd:
            return
        user32 = _dll("user32")
        for timer in (TIMER_TICK, TIMER_FRAME, TIMER_FIRST):
            user32.KillTimer(hwnd, timer)
        self._frame_running = False
        if self.visible:
            self.visible = False
            user32.ShowWindow(hwnd, SW_HIDE)
            if self._layers is not None:
                self._layers.hide()
                self._layers.forget()
            self.hidden_at = time.monotonic()
        self._end_opening()
        self._faces, self._face_states = {}, None
        self.hover = self.pressed = self.focus = None
        self._painted_plan = None
        # A change made while it is closed is simply there when it opens again.
        self._switches, self._glides = None, {}
        self._spoken = []
        self._fit = None

    # ------------------------------------------------------------------- appearance
    def _read_look(self):
        """Ask Windows again how to draw: High Contrast, its app mode and its motion setting - on every
        opening and whenever Windows says a setting changed, never per frame. High Contrast moves nothing
        either, and outranks the theme and the design (the product's own, adopted with the theme).

        These three, and since v0.6.11 Windows' text size, are the only questions this window asks
        Windows about how to look, and they go through `look` rather than by name: a test that draws
        without a screen replaces them, and through the module there is one place to do it whichever
        file is asking.
        """
        text = look.text_scale()
        if text != self._text:
            self._text, self._fit = text, None
        self._contrast = look.high_contrast()
        self._apps_light = look.apps_use_light_theme()
        self._reduced = look.reduced_motion() or self._contrast
        self._still = self._ask_still()
        self._theme = effective_theme(theme_setting(), self._apps_light)
        self._design = design_setting()

    def _ask_still(self) -> bool:
        """Whether battery saver or a locked session holds what moves (`held`): asked on each opening and once a second
        while it is open (the one-second tick), never per frame - the window's light asks as often (Motion.Ambient)."""
        try:
            return bool(self.held()) if self.held is not None else False
        except Exception:
            return False

    def _holds(self) -> bool:
        """Whether nothing may move now: a stopper (`_reduced`) or battery saver or a locked session (`_still`)."""
        return self._reduced or self._still

    def _follow_theme(self):
        """The theme (the setting, the app mode last read) and the stored design; a change redraws it all."""
        theme, design = effective_theme(theme_setting(), self._apps_light), design_setting()
        if (theme, design) != (self._theme, self._design):
            self._theme, self._design = theme, design
            self._static_dirty = True

    def follow_settings(self, values):
        """Take up what a read of the stored settings says: the language, the theme, the design, Reduce motion.

        The icon hands over the same things before each opening; this is for a change made while
        the popup is open, which then shows within one read.
        """
        if not isinstance(values, dict):
            return
        adopt_settings(values)
        strings = vocabulary(values.get("interface_language"))
        with self._lock:
            if strings != (self._strings if self._strings is not None else self.model.strings):
                self._strings = strings                    # applied by the next rebuild, as set_strings is
        self._reduced = look.reduced_motion() or self._contrast

    # ------------------------------------------------------------------- presenting
    def _screen_now(self):
        user32 = _dll("user32")
        with _PerMonitorDpi():
            icon = self.anchor() if self.anchor else None
            point = W.POINT()
            user32.GetCursorPos(C.byref(point))
            cursor = (point.x, point.y)
            probe = W.RECT(*(icon or (cursor[0], cursor[1], cursor[0] + 1, cursor[1] + 1)))
            monitor = user32.MonitorFromRect(C.byref(probe), MONITOR_DEFAULTTONEAREST)
            info = MONITORINFO()
            info.cbSize = C.sizeof(MONITORINFO)
            user32.GetMonitorInfoW(monitor, C.byref(info))
            dpi = 0
            try:
                shcore = _dll("shcore")
                x, y = W.UINT(0), W.UINT(0)
                if shcore.GetDpiForMonitor(C.c_void_p(monitor), 0, C.byref(x), C.byref(y)) == 0:
                    dpi = x.value
            except Exception:
                dpi = 0
        work, whole = info.rcWork, info.rcMonitor
        return {"icon": icon, "cursor": cursor, "dpi": dpi or self.dpi or 96,
                "work": (work.left, work.top, work.right, work.bottom),
                "monitor": (whole.left, whole.top, whole.right, whole.bottom)}

    def _present(self, activate=True, origin=None):
        user32 = _dll("user32")
        self._pending_show = None
        user32.KillTimer(self.hwnd, TIMER_FIRST)
        self._screen = self._screen_now()
        self.dpi = self._screen["dpi"]
        self._fit = None                 # fitted to this screen, this opening
        plan = self._rebuild(time.time())
        if self.keyboard and self.focus is None:
            order = focus_order(plan["targets"])
            self.focus = order[0] if order else None
        self._move(plan, origin)
        self._frame_theme()
        self._start_opening()
        self.visible = True
        if self._card:
            self._push()                 # its first picture is on the layers before they show: never an empty frame
        if self._card:
            self._layers.show()
        else:
            user32.InvalidateRect(self.hwnd, None, False)
        user32.ShowWindow(self.hwnd, SW_SHOW if activate else SW_SHOWNOACTIVATE)
        if activate:
            user32.SetForegroundWindow(self.hwnd)
            user32.SetFocus(self.hwnd)
        user32.SetTimer(self.hwnd, TIMER_TICK, 1000, None)
        self._sync_frames()
        if not self._card:
            user32.UpdateWindow(self.hwnd)
        self._speak()

    def _move(self, plan, origin=None):
        """Where it opens: beside the icon, SPACING m from the taskbar and the work area's edges. Since v0.6.24 that is
        the card's own edge - the visible popup keeps the gap the grey window kept, as the notification card keeps it
        from the taskbar (ui/card/stack.py) and as Windows' own flyouts stand - with its shadow reaching into the gap;
        `origin`, and `_home`, are then the card's corner. A plain window is placed by its whole canvas, as before."""
        width, height = plan["size"]
        if self._card:
            card = plan["card"]
            width, height = card[2] - card[0], card[3] - card[1]
        screen = self._screen
        if origin is not None:
            x, y = origin
        else:
            gap = int(round(brand.SPACING["m"] * self.dpi / 96.0))
            x, y, _ = place((width, height), screen["work"], screen["monitor"], screen["icon"],
                            screen["cursor"], gap=gap)
        self._origin, self._home = origin, (x, y)
        if self._card:
            if self.visible:
                self._push()                     # its new size, and place, at once
            return
        with _PerMonitorDpi():
            _dll("user32").SetWindowPos(self.hwnd, C.c_void_p(HWND_TOPMOST), x, y + self._below, width, height,
                                        SWP_NOACTIVATE)
        self._shape(width, height)

    def _rebuild(self, now):
        with self._lock:
            strings, self._strings = self._strings, None
        if strings is not None:
            self.model.strings = strings
            self.locale = locale_of(strings)
        self._follow_theme()
        vm = self.model.view(now)
        self.day_view(vm, now)
        # The light's cycle starts with the light, not the word: "attention" is a grey dot that does not
        # move for a watcher not known to be running and an amber one that breathes for one that is.
        if vm["light"] != self._state:
            self._state = vm["light"]
            self._state_since = time.monotonic()
        if self._fit is None:
            self._fit = self._fitting(vm)
        plan = self._renderer.layout(vm, self.dpi / 96.0 * self._fit, self.locale)
        self._vm, self._plan = vm, plan
        self._static_dirty = True
        self._follow_switches(plan)
        return plan

    def _fitting(self, vm):
        """v0.6.11: the text size the popup is drawn at - Windows' (`_text`), which draws the whole popup that
        much larger, words and what holds them alike, so nothing in it is cut - but never taller or wider than
        the screen it opens on holds (textsize.fitting): the largest that fits there, where the one asked for
        would not. 1 without a screen to measure. Worked out once an opening (`_fit`), from what it first shows,
        and again only when the text size or the display's scale changes: at most three tasks, the popup's
        height moves little while it is open."""
        if self._text <= 1.0 or not self._screen:
            return 1.0
        left, top, right, bottom = self._screen["work"]
        gap = 2 * int(round(brand.SPACING["m"] * self.dpi / 96.0))
        usual = self._renderer.layout(vm, self.dpi / 96.0, self.locale)["size"]
        return textsize.fitting(self._text, usual, (right - left - gap, bottom - top - gap))

    def _follow_switches(self, plan):
        """Start a glide for each switch now drawn the other way from the last layout on screen."""
        seen = {item["target"]: bool(item["checked"]) for item in plan["items"] if item["kind"] == "switch"}
        previous = self._switches if self.visible else None
        self._glides = next_glides(seen, previous, self._glides, time.monotonic() * 1000.0,
                                   animate=self.visible and not self._holds())
        self._switches = seen if self.visible else None

    def _glide_amounts(self):
        """{target: how far on} for the switches still gliding; finished glides are let go."""
        now = time.monotonic() * 1000.0
        amounts = {}
        for target, glide in list(self._glides.items()):
            amount, done = glide_amount(glide, now)
            if done:
                del self._glides[target]
            else:
                amounts[target] = amount
        return amounts

    def _update(self, now=None):
        if self.hwnd is None or self._renderer is None:
            return
        previous = self._plan["size"] if self._plan else None
        plan = self._rebuild(time.time() if now is None else now)
        if self.visible and plan["size"] != previous and self._screen is not None:
            self._move(plan, getattr(self, "_origin", None))
        order = focus_order(plan["targets"])
        if self.focus is not None and self.focus not in order:
            self.focus = order[0] if order and self.keyboard else None
        if self.visible:
            self._frame_theme()
        self._sync_frames()
        self._redraw()
        self._speak()

    def _speak(self):
        """v0.6.11: tell a screen reader what changed since it was last told (access.announce) - the rows, a
        switch's state, where the keyboard is - while the popup is on screen."""
        items = access.accessible_items(self._vm, self._plan, self.focus if self.keyboard else None, None,
                                        self.model.strings)
        before, self._spoken = self._spoken, items
        if before:
            access.announce(self, before, items)

    def _since_state_ms(self):
        return (time.monotonic() - self._state_since) * 1000.0

    def _sync_frames(self):
        user32 = _dll("user32")
        if self._holds() and (self._opening is not None or self._faces):
            self._end_opening()                  # held while it opens or glides: simply where it is going (v0.6.23)
            self._faces = {}
        quick = bool(self._faces) or self._opening is not None     # a one-shot glide: the card's quicker frames
        wanted = (self.visible and self._vm is not None
                  and (bool(self._glides) or quick
                       or animates(self._vm["light"], self._since_state_ms(), reduced=self._holds())
                       or (bool(self._vm.get("scene")) and not self._holds()) or self.sweeping()))
        interval = GLIDE_FRAME_MS if quick else FRAME_MS
        if wanted and (not self._frame_running or interval != self._frame_ms):
            user32.SetTimer(self.hwnd, TIMER_FRAME, interval, None)
            self._frame_running, self._frame_ms = True, interval
        elif not wanted and self._frame_running:
            user32.KillTimer(self.hwnd, TIMER_FRAME)
            self._frame_running, self._frame_ms = False, None

    def frame(self):
        """The halo for this instant, its cycle starting with its state, as the window's does."""
        if self._vm is None:
            return None
        since = self._since_state_ms()
        return halo(self._vm["light"], since, since, reduced=self._holds(), design=self._design)

    def render(self):
        """Draw the current view into the canvas and return it (the tests read it back)."""
        if self._plan is None:
            self._rebuild(time.time())
        look = (self._theme, self._design, self._contrast)
        if (self._renderer.theme, self._renderer.design, self._renderer.contrast) != look:
            # The halo band saved with the last whole frame is in the old colours.
            self._renderer.theme, self._renderer.design, self._renderer.contrast = look
            self._static_dirty = True
        if self._glides or self._faces:
            # A switch on the move is drawn over the ground every frame, and the frame after its
            # glide ends draws it back into the ground where it has come to rest; a button's face likewise.
            self._static_dirty = True
        faces = self._face_glides()
        self.step_hidden()
        if self._static_dirty or self._renderer.halo_plan is not self._plan:
            self._static_dirty, self._rows = False, None           # a whole frame
            return self._renderer.draw(self._vm, self._plan, frame=self.frame(), hover=self.hover,
                                       pressed=self.pressed, focus=self.focus if self.keyboard else None,
                                       glides=self._glide_amounts(), scene_ms=scene_ms(self._holds(), self._scene_since),
                                       faces=faces)
        canvas = self._renderer.draw_halo(self._plan, self.frame())
        self._rows = self._renderer.halo_rows                     # v0.6.24: all a frame of the light changes
        scene = next((item for item in self._plan["items"] if item["kind"] == "scene"), None)
        if scene is None or not self._vm.get("scene") or self._holds():
            return canvas
        top, bottom = int(scene["rect"][1]), int(math.ceil(scene["rect"][3]))
        self._rows = (min(self._rows[0], top), max(self._rows[1], bottom)) if self._rows else (top, bottom)
        return self._renderer.draw_scene(self._plan, scene_ms(False, self._scene_since))

    def _invalidate(self):
        """Something other than the halo changed: the next frame is drawn whole."""
        self._static_dirty = True
        self._redraw()

    # ------------------------------------------------------------ a row's own menu (v0.6.11)
    def _context_menu(self, lparam):
        """A task row's own menu: at the pointer on the row under it, or - from the keyboard - on the row
        whose switch has the focus. Its items are that row's as it was drawn (model.row_menu); what is
        chosen is done exactly as a click on the row's switch is, bound to the row's identities. Since
        v0.6.20 it is the drawn menu the icon's is (menuwindow.Menu), and Windows' own where that cannot open."""
        plan = self._painted_plan
        if plan is None or not self.hwnd:
            return
        user32 = _dll("user32")
        point = W.POINT()
        if (lparam & 0xFFFFFFFF) == 0xFFFFFFFF:            # the keyboard: the focused row, at its corner
            key = self.focus[1] if self.focus and self.focus[0] == "check" else None
            rect = dict(plan.get("rows") or ()).get(key)
            if rect is None:
                return
            dx, dy = self._client_offset()
            point.x, point.y = (rect[2] if plan.get("rtl") else rect[0]) - dx, rect[1] - dy
            user32.ClientToScreen(self.hwnd, C.byref(point))
        else:
            point.x = C.c_short(lparam & 0xFFFF).value
            point.y = C.c_short((lparam >> 16) & 0xFFFF).value
            inside = W.POINT(point.x, point.y)
            user32.ScreenToClient(self.hwnd, C.byref(inside))
            dx, dy = self._client_offset()
            inside.x, inside.y = inside.x + dx, inside.y + dy
            key = next((key for key, (left, top, right, bottom) in plan.get("rows") or ()
                        if left <= inside.x < right and top <= inside.y < bottom), None)
        entries = self.model.menu_for(key) if key else []
        if not entries:
            return
        numbered, actions = menu_numbered(entries)

        def run(command):
            action = actions.get(command)
            if action is None or not self.model.begin(action):
                return
            if action[0] == "dashboard_row":     # v0.6.23: the Dashboard's own dialog for the row; the popup closes
                self.hide()
            self._run(action)
            self._update()
        if self._draw_row_menu(numbered, run, (point.x, point.y)):
            return
        if self.theme_menu is not None:
            try:
                self.theme_menu()
            except Exception as exc:
                self.log("tray popup menu theme failed (%s)" % type(exc).__name__)
        menus = []

        def build(items):
            menu = user32.CreatePopupMenu()
            menus.append(menu)
            for entry in items:
                if entry is None:
                    user32.AppendMenuW(menu, MF_SEPARATOR, 0, None)
                    continue
                flags = MF_STRING | (0 if entry["enabled"] else MF_GRAYED) | (MF_CHECKED if entry["checked"] else 0)
                if entry["items"]:
                    user32.AppendMenuW(menu, flags | MF_POPUP, build(entry["items"]), entry["text"])
                    continue
                user32.AppendMenuW(menu, flags, entry["id"], entry["text"])
            return menu
        try:
            # Right to left, the menu is laid out mirrored and opens leftward from its point (v0.6.11).
            direction = TPM_LAYOUTRTL | TPM_RIGHTALIGN if plan.get("rtl") else 0
            chosen = user32.TrackPopupMenu(build(numbered), TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY | direction,
                                           point.x, point.y, 0, self.hwnd, None)
            user32.PostMessageW(self.hwnd, 0, 0, 0)        # WM_NULL: a click elsewhere closes it (as the icon's)
        finally:
            user32.DestroyMenu(menus[0])        # its submenus go with it
        run(chosen)

    def _draw_row_menu(self, entries, run, point) -> bool:
        """The row's menu drawn at `point` (v0.6.20), the keyboard handed back to the popup as it closes, the popup
        closed with it when something else is clicked. False when Windows' menu is to open instead: nothing to make
        the drawn one with, one that broke before or breaks now (logged, and given up for this popup's life), or an
        opening Windows refused the foreground - the icon's menu's cases (ui/tray/menu.py)."""
        if self.make_menu is None or self._row_menu is False or not self.hwnd:
            return False
        try:
            if self._row_menu is None:
                self._row_menu = self.make_menu()
            return bool(self._row_menu.open(entries, self.model.strings, run, point=point, owner=self.hwnd,
                                            on_leave=self.hide))
        except Exception as exc:
            self.log("tray popup menu drawn unavailable (%s)" % type(exc).__name__)
            menu, self._row_menu = self._row_menu, False
            if menu:
                try:
                    menu.destroy()
                except Exception:
                    pass
            return False

    def _menu_has(self, hwnd) -> bool:
        """Whether `hwnd` is the drawn row menu's window: the popup stays open while its own menu has the focus."""
        menu = self._row_menu
        return bool(menu) and bool(hwnd) and menu.hwnd == hwnd

    def _activate(self, target):
        action = self.model.action_for(target)
        if action is None:
            return
        if action[0] == "dashboard":
            self.hide()
            self._run(action)
            return
        if not self.model.begin(action):
            return
        self._run(action)
        self._update()
