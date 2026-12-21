"""Sample a single marker pixel in the synthetic window on X11 or Windows."""
from contextlib import contextmanager
import ctypes as c
import os
import re
import subprocess
import sys
import time


@contextmanager
def windows(pid):
    from ctypes import wintypes as w

    user = c.WinDLL("user32")
    gdi = c.WinDLL("gdi32")
    user.FindWindowW.argtypes = [w.LPCWSTR, w.LPCWSTR]
    user.FindWindowW.restype = w.HWND
    user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
    user.GetClientRect.argtypes = [w.HWND, c.POINTER(w.RECT)]
    user.GetDC.argtypes = [w.HWND]
    user.GetDC.restype = w.HDC
    user.ReleaseDC.argtypes = [w.HWND, w.HDC]
    gdi.GetPixel.argtypes = [w.HDC, c.c_int, c.c_int]
    hwnd = user.FindWindowW(None, "Peel latency")
    owner, rect = w.DWORD(), w.RECT()
    if hwnd:
        user.GetWindowThreadProcessId(hwnd, c.byref(owner))
    if owner.value != pid or not user.GetClientRect(hwnd, c.byref(rect)):
        raise ValueError("Cannot identify the synthetic Win32 window")
    dc = user.GetDC(hwnd)
    if not dc:
        raise ValueError("Cannot sample the latency marker")
    try:

        def pixel():
            color = gdi.GetPixel(dc, rect.right // 2, rect.bottom - 10)
            return color & 255, (color >> 8) & 255

        yield pixel
    finally:
        user.ReleaseDC(hwnd, dc)


@contextmanager
def x11(pid):
    if not os.environ.get("DISPLAY"):
        raise ValueError("Native timing needs X11 or XWayland")
    tree = subprocess.check_output(["xwininfo", "-root", "-tree"], text=True, errors="replace")
    for wid, width, height in re.findall(r'(0x[0-9a-fA-F]+) "Peel latency".*? (\d+)x(\d+)\+', tree):
        owner = subprocess.check_output(["xprop", "-id", wid, "_NET_WM_PID"], text=True)
        if owner.rstrip().endswith(f"= {pid}"):
            break
    else:
        raise ValueError("Cannot identify the synthetic X11 window")
    lib = c.CDLL("libX11.so.6")
    lib.XOpenDisplay.argtypes = [c.c_char_p]
    lib.XOpenDisplay.restype = c.c_void_p
    lib.XCloseDisplay.argtypes = [c.c_void_p]
    lib.XGetImage.argtypes = [c.c_void_p, c.c_ulong, c.c_int, c.c_int, c.c_uint, c.c_uint, c.c_ulong, c.c_int]
    lib.XGetImage.restype = c.c_void_p
    lib.XGetPixel.argtypes = [c.c_void_p, c.c_int, c.c_int]
    lib.XGetPixel.restype = c.c_ulong
    lib.XDestroyImage.argtypes = [c.c_void_p]
    display = lib.XOpenDisplay(None)
    if not display:
        raise ValueError("Cannot open X11 display")
    try:

        def pixel():
            image = lib.XGetImage(display, int(wid, 16), int(width) // 2, int(height) - 10, 1, 1, -1, 2)
            if not image:
                raise ValueError("No pixel returned for the X11 latency marker")
            try:
                color = lib.XGetPixel(image, 0, 0)
                return (color >> 16) & 255, (color >> 8) & 255
            finally:
                lib.XDestroyImage(image)

        yield pixel
    finally:
        lib.XCloseDisplay(display)


@contextmanager
def observe(pid):
    with windows(pid) if sys.platform == "win32" else x11(pid) as pixel:

        def wait(color):
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                red, green = pixel()
                if (color == "red" and red > 180 and green < 80) or (
                    color == "green" and green > 180 and red < 80
                ):
                    return time.monotonic_ns(), "sampled", None
                time.sleep(0.001)
            raise ValueError("No matching gallery frame. Keep the timing window visible and unobscured.")

        yield wait
