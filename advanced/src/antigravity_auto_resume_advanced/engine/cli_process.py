# ADVANCED-EDITION-CODE: in the advanced edition's archive, never the standard one's.
"""A hidden, job-owned agy process with a single bounded stream-json submission."""
from __future__ import annotations

import ctypes
import json
import os
import queue
import subprocess
import threading
import time

from antigravity_auto_resume.win.childless import CREATE_SUSPENDED
from ..win.job import _ExtendedLimits, _kernel

START_SECONDS = 45
MAX_LINE = 256 * 1024
# The lifetime of the job is the lifetime of this watcher. Tools can run in the job, but cannot outlive it.
KILL_ON_CLOSE = 0x2000
ACTIVE_PROCESS = 0x8


class Child:
    def __init__(self, argv, cwd, *, version=False):
        self.job = None
        self._close_lock = threading.Lock()
        self.child = subprocess.Popen(argv, cwd=str(cwd), shell=False,
                                      stdin=subprocess.DEVNULL if version else subprocess.PIPE,
                                      stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                      creationflags=subprocess.CREATE_NO_WINDOW | CREATE_SUSPENDED)
        try:
            kernel = _kernel()
            self.job = kernel.CreateJobObjectW(None, None)
            limits = _ExtendedLimits()
            limits.basic.flags = KILL_ON_CLOSE | (ACTIVE_PROCESS if version else 0)
            if version:
                limits.basic.active_process_limit = 1
            if not self.job or not kernel.SetInformationJobObject(
                    self.job, 9, ctypes.byref(limits), ctypes.sizeof(limits)):
                raise OSError("job limits unavailable")
            if not kernel.AssignProcessToJobObject(self.job, int(self.child._handle)):
                raise OSError("job assignment unavailable")
            resume = ctypes.WinDLL("ntdll").NtResumeProcess
            resume.argtypes = [ctypes.wintypes.HANDLE]
            resume.restype = ctypes.c_long
            if resume(int(self.child._handle)) != 0:
                raise OSError("child could not resume")
        except BaseException:
            try:
                self.child.kill()
                self.child.wait(timeout=2)
            finally:
                self.close()
                if self.child.stdin is not None:
                    self.child.stdin.close()
                self.child.stdout.close()
            raise

    def close(self):
        with self._close_lock:
            if self.job:
                _kernel().CloseHandle(self.job)
                self.job = None

    def stop(self):
        # Closing this handle ends exactly the children assigned to our job.
        self.close()

    def version(self, timeout=10):
        try:
            out, _ = self.child.communicate(timeout=timeout)
            return out if self.child.returncode == 0 and len(out) <= MAX_LINE else b""
        finally:
            self.close()


class StreamRun:
    """Keep only init identity and lifecycle; discard every subsequent output byte."""
    def __init__(self, child, *, clock=time.monotonic):
        self.owner, self.child, self.clock = child, child.child, clock
        self.init = queue.Queue(maxsize=1)
        self.reader = threading.Thread(target=self._read, name="agy-output", daemon=True)
        self.reader.start()

    def _read(self):
        try:
            line = self.child.stdout.readline(MAX_LINE + 1)
            if len(line) <= MAX_LINE:
                event = json.loads(line)
                details = event.get("init") if isinstance(event, dict) and event.get("event") == "init" else None
                if isinstance(details, dict):
                    self.init.put((event.get("conversation_id"), details.get("cwd"),
                                   details.get("model"), details.get("permission_mode")))
                else:
                    self.init.put(None)
            else:
                self.init.put(None)
        except Exception:
            self.init.put(None)
        finally:
            try:
                while self.child.stdout.read(64 * 1024):
                    pass
            except OSError:
                pass
            finally:
                self.child.stdout.close()

    def wait_init(self, deadline):
        try:
            return self.init.get(timeout=max(0, deadline - self.clock()))
        except queue.Empty:
            return None

    def submit(self, text, deadline):
        """Once a write is attempted its result can never prove nondelivery."""
        line = (json.dumps({"event": "user", "message": {"content": text}},
                           ensure_ascii=False) + "\n").encode("utf-8")
        settled = queue.Queue(maxsize=1)

        def write():
            try:
                if self.child.stdin.write(line) != len(line):
                    settled.put(False)
                    return
                self.child.stdin.flush()
                self.child.stdin.close()
                settled.put(True)
            except Exception:
                settled.put(False)

        writer = threading.Thread(target=write, name="agy-input", daemon=True)
        writer.start()
        try:
            return settled.get(timeout=max(0, deadline - self.clock()))
        except queue.Empty:
            self.owner.stop()
            return False

    def close_empty(self):
        try:
            self.child.stdin.close()
            self.child.wait(timeout=2)
        except (OSError, subprocess.TimeoutExpired):
            pass
        finally:
            self.owner.stop()

    def stop(self):
        self.owner.stop()
