Antigravity Auto Resume for Windows
===================================

Double-click Install.cmd.

That is the whole installation. It brings its own Python, so nothing else needs to
be installed, and it asks no questions - safe recommended settings are already on.
The one exception: if this archive is the other edition of what is installed
(standard or advanced), it asks before changing the edition, and no is the default.

Requirements
  - Windows 10 or 11
  - The Google Antigravity 2.0 desktop app, run at least once
  - Optional: Antigravity's agy command line. Without it, conversations stopped by
    a usage limit are continued after the reset, but not those a temporary error
    stopped.

No administrator rights. No Windows service, no scheduled task. Everything it
registers belongs to your user account only.

Re-run Install.cmd to update or repair; your settings and anything waiting to be
recovered are kept.

Close Antigravity before you update, repair or uninstall. While it is open it runs
this program's plugin, so its files cannot be replaced: Install.cmd and
Uninstall.cmd then stop, change nothing and ask you to close it first.

To add a shortcut on your Desktop, run Install.cmd with -DesktopShortcut. With
-NoDesktopShortcut it removes this installation's. With neither, it stays as it is.

Uninstall.cmd removes the program but keeps your settings. To remove those too,
run it with -Purge.

After installing, an icon sits in the notification area while the watcher runs.
Its menu opens the window, pauses recovery and stops the watcher.

To see what it is doing, or to change anything: Start Menu > Antigravity Auto Resume.
Or in Antigravity: open Auto Resume from the plugins in the left sidebar or beside
a conversation, or ask: open auto resume settings

https://github.com/songyb111-gachon/antigravity-auto-resume-windows
