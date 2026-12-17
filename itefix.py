#!/usr/bin/env python3
"""
itefix: dump, check and repair the ITE keyboard controller of ASUS ROG laptops
that got stuck in "ITE Upgrade Mode" (USB 048D:89DB, keyboard dead even in BIOS).

Works on Linux (hidraw) and Windows (hid.dll). No dependencies, just Python 3.8+.
The flash protocol is the one used by the official ASUS "ROG Keyboard Firmware Update"
tool (figured out by fosfuchs/kbfw). Read the README before writing anything.

It never erases or writes the bootloader (0x0000-0x1FFF) or the ISP block
(0x1E000-0x1FFFF). As long as those two are alive the controller always comes back
in 048D:89DB mode and can be flashed again.
"""
import argparse
import hashlib
import os
import re
import struct
import sys
import time

VERSION = "0.6.0"

ITE_VID, ITE_PID = 0x048D, 0x89DB
ASUS_VID = 0x0B05
NKEY_PIDS = {0x19B6: "N-KEY Device", 0x1A30: "N-KEY Device (Flow Z13)", 0x1866: "N-KEY Device",
             0x1869: "N-KEY Device", 0x1854: "N-KEY Device", 0x1A0E: "N-KEY Device"}

CHIP_SIZE = 0x40000
SECTOR = 0x400
BLOCK = 56
ISP_BLOCK = (0x1E000, 0x20000)
FGA_HEADER = b"$INVENTEC"
MAX_LEAK_BITS = 8


# ----------------------------------------------------------------------------- output

def say(*a):
    print(*a, flush=True)


def die(msg, code=1):
    print("error: " + msg, file=sys.stderr, flush=True)
    sys.exit(code)


# ----------------------------------------------------------------------------- firmware image parsing

def load_image(path):
    """Accept a raw 256 KiB chip dump or an official ASUS FGA image ($INVENTEC header + chip data)."""
    data = open(path, "rb").read()
    if data[:len(FGA_HEADER)] == FGA_HEADER:
        chip = data[0x100:]
        kind = "ASUS FGA image"
    else:
        chip = data
        kind = "raw dump"
    if len(chip) > CHIP_SIZE:
        die(f"{path}: too big for a 256 KiB chip ({len(chip)} bytes)")
    chip = chip + b"\xff" * (CHIP_SIZE - len(chip))
    return chip, kind


def find_descriptor(img):
    """App slot table: 2 x [start, end, base] (LE u32), then u8 slot select, u8, u16 chip id.
    Seen at 0x3C030 (GU605 .415), 0x3C400 (Strix G614 images), 0x3FC00 (Zephyrus 2021-2022:
    GA401QC, GA503, GU603ZW, platforms FGA01200 / FGA01300, app B blank. found by puneethsaiN, issue #6)
    and 0x31830 (ProArt P16 H7606, app B ends at 0x317FF, issue #3). always after the end of app B,
    so a copy of the table inside the app code is never taken for the real one."""
    for off in range(0x22000, CHIP_SIZE - 0x18, 2):
        s0, e0, b0, s1, e1, b1 = struct.unpack_from("<6I", img, off)
        if b0 == 0x2000 and s0 == b0 + 2 and b1 == 0x20000 and s1 == b1 + 2 \
                and 0x4000 < e0 < ISP_BLOCK[0] and 0x22000 < e1 < 0x3C000 and off > e1:
            chip_id = struct.unpack_from("<H", img, off + 0x1A)[0]
            return {"offset": off, "slots": [(s0, e0, b0), (s1, e1, b1)],
                    "select": img[off + 0x18], "chip_id": chip_id}
    return None


def slot_ok(img, slot):
    start, end, base = slot
    stored = (img[base] << 8) | img[base + 1]
    calc = (-sum(img[start:end + 1])) & 0xFFFF
    return stored == calc, stored, calc


def slot_state(img, slot):
    """'ok', 'bad' or 'blank' (all FF: the 2021-22 Zephyrus chips never use app B)"""
    start, end, base = slot
    if img[base:end + 1] == b"\xff" * (end + 1 - base):
        return "blank"
    return "ok" if slot_ok(img, slot)[0] else "bad"


def strings_at(img, prefix):
    out, i = [], img.find(prefix)
    while i != -1:
        j = i
        while j < len(img) and 32 <= img[j] < 127:
            j += 1
        out.append((i, img[i:j].decode()))
        i = img.find(prefix, j)
    return out


def slot_sectors(slot):
    start, end, base = slot
    return list(range(base, (end + 1 + SECTOR - 1) // SECTOR * SECTOR, SECTOR))


def describe(img, label=""):
    """Print what is inside an image. Returns the parsed descriptor (or None)."""
    say(f"== {label}")
    boot = strings_at(img[:0x2000], b"IT8")
    fw = strings_at(img, b"FGA")
    say("  bootloader : " + (boot[0][1] if boot else "not recognized"))
    names = sorted({n.strip() for _, n in fw if n.count(".") == 2})
    say("  firmware   : " + (", ".join(names) if names else "no FGA name found"))
    chips = sorted({n for _, n in strings_at(img, b"ITE82")})
    if chips:
        say("  chip       : " + ", ".join(chips))
    d = find_descriptor(img)
    if not d:
        say("  slot table : not found (unknown layout, itefix will not write to this chip)")
        return None
    say(f"  slot table : at {d['offset']:#x}, chip id {d['chip_id']:#06x}, boots slot {'AB'[d['select'] & 1]} first")
    for name, slot in zip("AB", d["slots"]):
        ok, stored, calc = slot_ok(img, slot)
        blank = slot_state(img, slot) == "blank"
        state = "blank" if blank else ("checksum OK" if ok else f"checksum BAD (stored {stored:#06x}, calc {calc:#06x})")
        say(f"  app {name}      : {slot[2]:#07x}-{slot[1]:#07x}  {state}")
        if not blank and not ok:
            extra = (stored - calc) & 0xFFFF
            if 0 < extra < 0x100:
                say(f"               sums {extra:#x} more than it should. leaks (0 -> 1) only ever add, "
                    f"so that looks like {bin(extra).count('1')} leaked bit(s), not a different firmware")
    return d


def leak_class(cur, ref):
    """Compare one sector. None = equal, ('leak', bits, offsets) = only 0->1 flips, ('other', off) otherwise."""
    if cur == ref:
        return None
    bits, where = 0, []
    for i, (c, r) in enumerate(zip(cur, ref)):
        if c != r:
            if r & ~c & 0xFF:
                return ("other", i)
            bits += bin(c & ~r & 0xFF).count("1")
            where.append(i)
    return ("leak", bits, where)


# ----------------------------------------------------------------------------- HID transports

class LinuxHid:
    def __init__(self, path):
        self.path = path
        self.fd = os.open(path, os.O_RDWR)
        self.flen = self._probe()

    @staticmethod
    def _ioc(nr, size):
        return (3 << 30) | (size << 16) | (ord("H") << 8) | nr

    def _probe(self):
        import fcntl
        for n in (65, 64, 66, 33, 129, 256):
            try:
                fcntl.ioctl(self.fd, self._ioc(7, n), bytearray(n))
                return n
            except OSError:
                pass
        raise OSError("cannot get a feature report from the device")

    def set_feature(self, payload):
        import fcntl
        buf = bytearray(self.flen)
        buf[1:1 + len(payload)] = payload
        fcntl.ioctl(self.fd, self._ioc(6, self.flen), buf)

    def get_feature(self):
        import fcntl
        buf = bytearray(self.flen)
        fcntl.ioctl(self.fd, self._ioc(7, self.flen), buf)
        return bytes(buf[1:])

    def close(self):
        try:
            os.close(self.fd)
        except OSError:
            pass

    @staticmethod
    def enumerate():
        """yield (vid, pid, path, name)"""
        import glob
        for p in sorted(glob.glob("/sys/class/hidraw/hidraw*/device/uevent")):
            vid = pid = None
            name = ""
            for line in open(p):
                if line.startswith("HID_ID="):
                    _, v, d = line.strip().split("=")[1].split(":")
                    vid, pid = int(v, 16), int(d, 16)
                elif line.startswith("HID_NAME="):
                    name = line.strip().split("=", 1)[1]
            if vid is not None:
                yield vid, pid, "/dev/" + p.split("/")[4], name


class WindowsHid:
    def __init__(self, path):
        import ctypes
        self.w = _win()
        self.path = path
        h = self.w.k32.CreateFileW(path, 0xC0000000, 3, None, 3, 0, None)
        if h is None or h == ctypes.c_void_p(-1).value:
            raise OSError(f"cannot open device (error {ctypes.get_last_error()})")
        self.h = h
        caps = _win_caps(self.w, h)
        self.flen = caps.FeatureReportByteLength or 65

    def set_feature(self, payload):
        import ctypes
        buf = (ctypes.c_ubyte * self.flen)()
        for i, b in enumerate(payload[:self.flen - 1]):
            buf[1 + i] = b
        if not self.w.hid.HidD_SetFeature(self.h, buf, self.flen):
            raise OSError(f"HidD_SetFeature failed ({ctypes.get_last_error()})")

    def get_feature(self):
        import ctypes
        buf = (ctypes.c_ubyte * self.flen)()
        if not self.w.hid.HidD_GetFeature(self.h, buf, self.flen):
            raise OSError(f"HidD_GetFeature failed ({ctypes.get_last_error()})")
        return bytes(buf[1:])

    def close(self):
        try:
            self.w.k32.CloseHandle(self.h)
        except Exception:
            pass

    @staticmethod
    def enumerate():
        import ctypes
        w = _win()
        guid = w.GUID()
        w.hid.HidD_GetHidGuid(ctypes.byref(guid))
        hdev = w.sa.SetupDiGetClassDevsW(ctypes.byref(guid), None, None, 0x12)
        if not hdev or hdev == ctypes.c_void_p(-1).value:
            return
        try:
            i = 0
            while True:
                ifd = w.SP_DEVICE_INTERFACE_DATA()
                ifd.cbSize = ctypes.sizeof(ifd)
                if not w.sa.SetupDiEnumDeviceInterfaces(hdev, None, ctypes.byref(guid), i, ctypes.byref(ifd)):
                    break
                i += 1
                need = ctypes.c_ulong(0)
                w.sa.SetupDiGetDeviceInterfaceDetailW(hdev, ctypes.byref(ifd), None, 0, ctypes.byref(need), None)
                if not need.value:
                    continue
                buf = ctypes.create_string_buffer(need.value)
                ctypes.c_ulong.from_buffer(buf).value = 8 if ctypes.sizeof(ctypes.c_void_p) == 8 else 6
                if not w.sa.SetupDiGetDeviceInterfaceDetailW(hdev, ctypes.byref(ifd), buf, need, None, None):
                    continue
                path = ctypes.wstring_at(ctypes.addressof(buf) + 4)
                h = w.k32.CreateFileW(path, 0, 3, None, 3, 0, None)
                if h is None or h == ctypes.c_void_p(-1).value:
                    continue
                try:
                    attr = w.HIDD_ATTRIBUTES()
                    attr.Size = ctypes.sizeof(attr)
                    if not w.hid.HidD_GetAttributes(h, ctypes.byref(attr)):
                        continue
                    name = ctypes.create_unicode_buffer(128)
                    w.hid.HidD_GetProductString(h, name, ctypes.sizeof(name))
                    try:
                        flen = _win_caps(w, h).FeatureReportByteLength
                    except OSError:
                        flen = 0
                    yield attr.VendorID, attr.ProductID, path, name.value + ("" if flen else " (no feature reports)")
                finally:
                    w.k32.CloseHandle(h)
        finally:
            w.sa.SetupDiDestroyDeviceInfoList(hdev)


_WIN = None


def _win():
    global _WIN
    if _WIN:
        return _WIN
    import ctypes
    from ctypes import wintypes

    class GUID(ctypes.Structure):
        _fields_ = [("Data1", ctypes.c_ulong), ("Data2", ctypes.c_ushort),
                    ("Data3", ctypes.c_ushort), ("Data4", ctypes.c_ubyte * 8)]

    class SP_DEVICE_INTERFACE_DATA(ctypes.Structure):
        _fields_ = [("cbSize", wintypes.DWORD), ("InterfaceClassGuid", GUID),
                    ("Flags", wintypes.DWORD), ("Reserved", ctypes.c_size_t)]

    class HIDD_ATTRIBUTES(ctypes.Structure):
        _fields_ = [("Size", wintypes.ULONG), ("VendorID", wintypes.USHORT),
                    ("ProductID", wintypes.USHORT), ("VersionNumber", wintypes.USHORT)]

    class HIDP_CAPS(ctypes.Structure):
        _fields_ = [("Usage", wintypes.USHORT), ("UsagePage", wintypes.USHORT),
                    ("InputReportByteLength", wintypes.USHORT), ("OutputReportByteLength", wintypes.USHORT),
                    ("FeatureReportByteLength", wintypes.USHORT), ("Reserved", wintypes.USHORT * 17),
                    ("NumberLinkCollectionNodes", wintypes.USHORT),
                    ("NumberInputButtonCaps", wintypes.USHORT), ("NumberInputValueCaps", wintypes.USHORT),
                    ("NumberInputDataIndices", wintypes.USHORT), ("NumberOutputButtonCaps", wintypes.USHORT),
                    ("NumberOutputValueCaps", wintypes.USHORT), ("NumberOutputDataIndices", wintypes.USHORT),
                    ("NumberFeatureButtonCaps", wintypes.USHORT), ("NumberFeatureValueCaps", wintypes.USHORT),
                    ("NumberFeatureDataIndices", wintypes.USHORT)]

    class W:
        pass

    w = W()
    w.GUID, w.SP_DEVICE_INTERFACE_DATA, w.HIDD_ATTRIBUTES, w.HIDP_CAPS = \
        GUID, SP_DEVICE_INTERFACE_DATA, HIDD_ATTRIBUTES, HIDP_CAPS
    w.k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    w.sa = ctypes.WinDLL("setupapi", use_last_error=True)
    w.hid = ctypes.WinDLL("hid", use_last_error=True)
    H = ctypes.c_void_p
    w.k32.CreateFileW.restype = H
    w.k32.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                                  wintypes.DWORD, wintypes.DWORD, H]
    w.k32.CloseHandle.argtypes = [H]
    w.sa.SetupDiGetClassDevsW.restype = H
    w.sa.SetupDiGetClassDevsW.argtypes = [ctypes.c_void_p, wintypes.LPCWSTR, wintypes.HWND, wintypes.DWORD]
    w.sa.SetupDiEnumDeviceInterfaces.argtypes = [H, ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD, ctypes.c_void_p]
    w.sa.SetupDiGetDeviceInterfaceDetailW.argtypes = [H, ctypes.c_void_p, ctypes.c_void_p, wintypes.DWORD,
                                                      ctypes.c_void_p, ctypes.c_void_p]
    w.sa.SetupDiDestroyDeviceInfoList.argtypes = [H]
    w.hid.HidD_GetHidGuid.argtypes = [ctypes.c_void_p]
    w.hid.HidD_GetAttributes.argtypes = [H, ctypes.c_void_p]
    w.hid.HidD_GetProductString.argtypes = [H, ctypes.c_void_p, wintypes.ULONG]
    w.hid.HidD_GetPreparsedData.argtypes = [H, ctypes.POINTER(ctypes.c_void_p)]
    w.hid.HidD_FreePreparsedData.argtypes = [ctypes.c_void_p]
    w.hid.HidP_GetCaps.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
    w.hid.HidP_GetCaps.restype = ctypes.c_long
    w.hid.HidD_SetFeature.argtypes = [H, ctypes.c_void_p, wintypes.ULONG]
    w.hid.HidD_GetFeature.argtypes = [H, ctypes.c_void_p, wintypes.ULONG]
    _WIN = w
    return w


def _win_caps(w, h):
    import ctypes
    pp = ctypes.c_void_p()
    if not w.hid.HidD_GetPreparsedData(h, ctypes.byref(pp)):
        raise OSError("HidD_GetPreparsedData failed")
    try:
        caps = w.HIDP_CAPS()
        if w.hid.HidP_GetCaps(pp, ctypes.byref(caps)) != 0x00110000:
            raise OSError("HidP_GetCaps failed")
        return caps
    finally:
        w.hid.HidD_FreePreparsedData(pp)


def backend():
    if sys.platform.startswith("linux"):
        return LinuxHid
    if sys.platform == "win32":
        return WindowsHid
    die("only Linux and Windows are supported")


def find_devices():
    found = []
    try:
        for vid, pid, path, name in backend().enumerate():
            if (vid, pid) == (ITE_VID, ITE_PID) or (vid == ASUS_VID and pid in NKEY_PIDS):
                found.append((vid, pid, path, name))
    except PermissionError:
        pass
    return found


def controller_state(devs):
    """stuck: 89DB with the interface the ISP protocol uses, unreachable: 89DB without it,
    normal: the ASUS N-KEY device, none: neither"""
    ite = [d for d in devs if (d[0], d[1]) == (ITE_VID, ITE_PID)]
    if any("no feature" not in d[3] for d in ite):
        return "stuck"
    if ite:
        return "unreachable"
    return "normal" if any(d[0] == ASUS_VID for d in devs) else "none"


def isp_path():
    for vid, pid, path, name in find_devices():
        if (vid, pid) == (ITE_VID, ITE_PID) and "no feature" not in name:
            return path
    return None


# ----------------------------------------------------------------------------- ISP protocol

class Chip:
    """Talks to the ITE ISP block (048D:89DB) with the ASUS updater protocol:
       D1 read 56 bytes, C2 erase one 1 KiB sector, C1/D0 fill the staging buffer
       (D0 replies with its 16 bit sum), C3+C0 program the staged sector."""

    def __init__(self, transport=None, writable=None):
        self.dev = transport or self._open()
        self.writable = writable or set()

    @staticmethod
    def _open(wait=30):
        t = time.time()
        while True:
            p = isp_path()
            if p:
                try:
                    return backend()(p)
                except PermissionError:
                    die("no permission to open the device. Run as root (Linux: sudo itefix ...).")
                except OSError:
                    pass
            if time.time() - t > wait:
                die("keyboard controller is not in ITE Upgrade Mode (048D:89DB), see 'itefix status'")
            time.sleep(0.5)

    def reopen(self):
        try:
            self.dev.close()
        except Exception:
            pass
        say("  device dropped off (the ISP block restarts itself every few minutes), waiting for it ...")
        self.dev = self._open(wait=120)

    def read_block(self, addr, n=BLOCK):
        for _ in range(3):
            try:
                self.dev.set_feature(bytes([0xD1, addr & 0xFF, (addr >> 8) & 0xFF, (addr >> 16) & 0xFF, n]))
                time.sleep(0.004)
                r = self.dev.get_feature()
            except OSError:
                time.sleep(0.05)
                continue
            if r[0] == 0xD1 and r[1:4] == bytes([addr & 0xFF, (addr >> 8) & 0xFF, (addr >> 16) & 0xFF]):
                return r[5:5 + n]
            time.sleep(0.05)
        raise IOError(f"read failed at {addr:#x}")

    def read_range(self, lo, hi):
        out = bytearray()
        a = lo
        while a < hi:
            try:
                out += self.read_block(a)
            except IOError:
                self.reopen()
                out += self.read_block(a)
            a += BLOCK
        return bytes(out[:hi - lo])

    def read_sector(self, s):
        return self.read_range(s, s + SECTOR)

    @staticmethod
    def _chunk(op, off, data):
        return bytes([op, off & 0xFF, off >> 8, len(data)]) + data

    def _guard(self, s):
        if s % SECTOR or s not in self.writable or s < 0x2000 or ISP_BLOCK[0] <= s < ISP_BLOCK[1]:
            raise SystemExit(f"refusing to touch sector {s:#x}")

    def _erase(self, s):
        self._guard(s)
        self.dev.set_feature(bytes([0xC2, s & 0xFF, (s >> 8) & 0xFF, (s >> 16) & 0xFF, 0x01, 0x00]))
        time.sleep(0.03)
        for _ in range(40):
            try:
                if self.read_sector(s) == b"\xff" * SECTOR:
                    return True
            except IOError:
                pass
            time.sleep(0.04)
        return False

    def _stage(self, d):
        for i in range(18):
            off, n = i * 57, (57 if i < 17 else 55)
            self.dev.set_feature(self._chunk(0xC1, off, d[off:off + n]))
            time.sleep(0.005)
        self.dev.set_feature(self._chunk(0xD0, 0x2AC, d[0x2AC:0x2AC + 57]))
        time.sleep(0.008)
        r = self.dev.get_feature()
        return r[1] | (r[2] << 8)

    def _program(self, s, d):
        self._guard(s)
        self.dev.set_feature(bytes([0xC3, s & 0xFF, (s >> 8) & 0xFF, (s >> 16) & 0xFF, 0x00, 0x04]))
        time.sleep(0.005)
        self.dev.set_feature(self._chunk(0xC0, 0x72, d[0x72:0x72 + 57]))
        time.sleep(0.008)
        self.dev.get_feature()

    def write_sector(self, s, d):
        self._guard(s)
        for attempt in range(1, 5):
            try:
                if not self._erase(s):
                    say(f"  {s:#07x}: erase not confirmed (try {attempt})")
                    continue
                if self._stage(d) != (sum(d) & 0xFFFF):
                    say(f"  {s:#07x}: staging checksum mismatch (try {attempt})")
                    continue
                self._program(s, d)
                time.sleep(0.05)
                if self.read_sector(s) == d:
                    return True
                say(f"  {s:#07x}: read-back mismatch (try {attempt})")
            except (OSError, IOError):
                self.reopen()
        return False


# ----------------------------------------------------------------------------- commands

def model_name():
    try:
        if sys.platform.startswith("linux"):
            return open("/sys/class/dmi/id/product_name").read().strip()
        if sys.platform == "win32":
            import winreg
            k = winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"HARDWARE\DESCRIPTION\System\BIOS")
            return winreg.QueryValueEx(k, "SystemProductName")[0]
    except Exception:
        pass
    return "unknown"


def cmd_status(a):
    say(f"itefix {VERSION}, laptop: {model_name()}")
    devs = find_devices()
    isp = [d for d in devs if (d[0], d[1]) == (ITE_VID, ITE_PID)]
    nkey = [d for d in devs if d[0] == ASUS_VID]
    for vid, pid, path, name in devs:
        say(f"  {vid:04x}:{pid:04x}  {path}  {name}")
    if nkey and not isp:
        say("keyboard controller runs normally. Nothing to fix.")
        return 0
    if isp:
        say("keyboard controller is stuck in ITE Upgrade Mode (048D:89DB).")
        say("next step: 'itefix dump' (read only), then 'itefix info <dump>'.")
        return 3
    if sys.platform.startswith("linux") and os.geteuid() != 0:
        say("nothing found. Try again with sudo.")
    else:
        say("no ASUS N-KEY or ITE Upgrade Mode device found.")
    return 1


def cmd_dump(a):
    chip = Chip()
    passes = []
    for p in range(1, a.passes + 1):
        t = time.time()
        img = chip.read_range(0, CHIP_SIZE)
        passes.append(img)
        say(f"  pass {p}: {time.time() - t:.0f}s sha256 {hashlib.sha256(img).hexdigest()[:16]}...")
    stable = all(x == passes[0] for x in passes)
    out = a.output or time.strftime("kbd-dump-%Y%m%d-%H%M%S.bin")
    with open(out, "wb") as f:
        f.write(passes[0])
    say(f"saved {out}  sha256 {hashlib.sha256(passes[0]).hexdigest()}")
    if not stable:
        say("WARNING: passes differ. Some cells read unstable. Run dump again, compare, keep the copy with valid checksums.")
    describe(passes[0], out)
    say("keep this file somewhere safe (cloud, phone). It is your clean copy for 'itefix refresh'.")
    return 0 if stable else 2


def cmd_info(a):
    img, kind = load_image(a.file)
    describe(img, f"{a.file} ({kind}, sha256 {hashlib.sha256(img).hexdigest()[:16]}...)")
    return 0


def _plan(chip, ref, d, slots, allow_changes):
    """Compare chip with reference. Returns sectors to write or exits on anything unsafe."""
    say("== comparing chip with reference (read only)")
    boot = chip.read_range(0, 0x2000)
    isp = chip.read_range(*ISP_BLOCK)
    bad_protected = []
    parts = [(0, boot), (ISP_BLOCK[0], isp)]
    if isp_blank(ref):
        # Official ASUS packages carry no ISP block (it is factory programmed), so there is
        # nothing to compare it with. Compensate with stricter checks on what we can compare.
        say("  note: the reference has no ISP block (official ASUS image). Not compared, never written.")
        if b"ITE82" not in isp:
            die("the ISP block on the chip looks blank or foreign, so there would be no way back "
                "if the new app fails. Nothing written.", 4)
        tbl = d["offset"]
        if chip.read_range(tbl, tbl + 0x1C) != ref[tbl:tbl + 0x1C]:
            die(f"the slot table at {tbl:#x} on the chip differs from the reference. Other layout or "
                "firmware generation. Nothing written.", 4)
        say(f"  slot table at {tbl:#x} on the chip is identical to the reference.")
        parts = [(0, boot)]
    for lo, data in parts:
        for off in range(0, len(data), SECTOR):
            c = leak_class(data[off:off + SECTOR], ref[lo + off:lo + off + SECTOR])
            if c:
                bad_protected.append((lo + off, c))
    if any(c[0] == "other" for _, c in bad_protected):
        die("bootloader / ISP block on the chip is different from the reference. Wrong reference "
            "(other model or other firmware build). Nothing written.", 4)
    for s, c in bad_protected:
        say(f"  WARNING: {c[1]} leaked bit(s) in protected sector {s:#x}. itefix will not touch it.")

    sectors, report = [], []
    for name in slots:
        slot = d["slots"]["AB".index(name)]
        ok, _, _ = slot_ok(ref, slot)
        if not ok:
            die(f"app {name} in the reference has a bad checksum, can't use it as a source.", 4)
        for s in slot_sectors(slot):
            cur, want = chip.read_sector(s), ref[s:s + SECTOR]
            c = leak_class(cur, want)
            if c and c[0] == "other" and not allow_changes:
                die(f"sector {s:#x} differs from the reference in a way that is not a charge leak. "
                    "Different firmware on chip? Nothing written. (use 'flash' if you really mean it)", 4)
            if c and c[0] == "leak" and c[1] > MAX_LEAK_BITS and not allow_changes:
                die(f"sector {s:#x} has {c[1]} leaked bits, too many to trust. Nothing written.", 4)
            if c:
                report.append((s, c))
            sectors.append(s)
    other = [s for s, c in report if c[0] != "leak"]
    for s, c in report:
        if c[0] == "leak" and c[1] > MAX_LEAK_BITS:
            say(f"  {s:#07x}: {c[1]} bits set, erased or half written, not a normal leak")
        elif c[0] == "leak":
            say(f"  {s:#07x}: {c[1]} leaked bit(s) at " + ", ".join(f"{s + i:#x}" for i in c[2][:6]))
        elif len(other) <= 6:
            say(f"  {s:#07x}: different content")
    if len(other) > 6:
        say(f"  {len(other)} sectors from {other[0]:#07x} to {other[-1]:#07x}: different content "
            "(another build, or an update that didn't finish)")
    if not report:
        say("  chip matches the reference (still rewriting, weak cells can read fine here and fail at boot)")
    return sectors


def _write(chip, ref, sectors, progress=None):
    say(f"== writing {len(sectors)} sectors")
    prot0 = chip.read_range(0, 0x2000) + chip.read_range(*ISP_BLOCK)
    t, failed = time.time(), []
    for i, s in enumerate(sectors, 1):
        if not chip.write_sector(s, ref[s:s + SECTOR]):
            failed.append(s)
        if progress:
            progress(i, len(sectors))
        if i % 10 == 0 or i == len(sectors):
            say(f"  {i}/{len(sectors)}  {time.time() - t:.0f}s  failed: {len(failed)}")
    say("== verify")
    bad = [s for s in sectors if chip.read_sector(s) != ref[s:s + SECTOR]]
    prot = chip.read_range(0, 0x2000) + chip.read_range(*ISP_BLOCK)
    say(f"  written sectors : {'OK' if not bad else 'MISMATCH ' + ', '.join(hex(s) for s in bad[:8])}")
    say(f"  bootloader + ISP block untouched: {'yes' if prot == prot0 else 'NO, THEY CHANGED. Do not power off, report this.'}")
    if prot != prot0:
        return 6
    if bad or failed:
        say("some sectors failed. Run the same command again, nothing is lost while the ISP block is alive.")
        return 5
    say("done. The controller loads the new app at its next restart: wait up to 10 minutes or power the laptop off and on.")
    return 0


def _ref_and_layout(path):
    ref, kind = load_image(path)
    d = describe(ref, f"reference {path} ({kind})")
    if not d:
        die("reference layout not recognized, refusing to write.", 4)
    return ref, d


def _confirm(a, text):
    if a.yes:
        return
    say(text)
    if input("type YES to continue: ").strip() != "YES":
        die("cancelled")


def cmd_refresh(a):
    ref, d = _ref_and_layout(a.ref)
    slots = a.slots.upper()
    chip = Chip(writable=set(s for n in slots for s in slot_sectors(d["slots"]["AB".index(n)])))
    sectors = _plan(chip, ref, d, slots, allow_changes=False)
    _confirm(a, f"about to erase and rewrite app {', '.join(slots)} ({len(sectors)} sectors) from the reference. "
                "Laptop on AC power, don't close the lid.")
    return _write(chip, ref, sectors)


def cmd_flash(a):
    ref, d = _ref_and_layout(a.image)
    slots = a.slots.upper()
    chip = Chip(writable=set(s for n in slots for s in slot_sectors(d["slots"]["AB".index(n)])))
    sectors = _plan(chip, ref, d, slots, allow_changes=True)
    _confirm(a, "flash writes app code that is DIFFERENT from what is on the chip. Only use an official "
                "ASUS image for your exact model. Bootloader and ISP block matched, so the layout fits.")
    return _write(chip, ref, sectors)


def cmd_check(a):
    ref, d = _ref_and_layout(a.ref)
    chip = Chip()
    _plan(chip, ref, d, "A", allow_changes=True)
    return 0


def cmd_auto(a):
    """for udev / scheduled task: refresh from the stored reference if the controller is stuck"""
    if not isp_path():
        say("controller is not in ITE Upgrade Mode, nothing to do")
        return 0
    a.slots, a.yes = "A", True
    return cmd_refresh(a)


REPO = "TeaFaris/ite-upgrade-mode-fix"
FW_BASE = f"https://raw.githubusercontent.com/{REPO}/main/firmware/"


def chip_firmware(img):
    """('GU605', '415') from the FGA name stored in the chip, or (None, None).
    some 2021 Strix store '$8252$' instead of the model name: then (None, '316')."""
    version = None
    for _, name in strings_at(img, b"FGA"):
        parts = [p.strip() for p in name.split(".")]
        if len(parts) == 3 and parts[1] and len(parts[2]) == 3 and parts[2].isdigit():   # a cut name ('.0') doesn't count
            if parts[1].isalnum():
                return parts[1], parts[2]
            version = version or parts[2]
    return None, version


def chip_branches(img):
    """first digit of every FGA version on the chip ('0' for .009, '4' for .409).
    ASUS ships .0xx and .4xx of the same model side by side with the same bootloader, and the config
    record at 0x3C030 has a matching byte (00 / 04). versions go up inside a branch (.007 -> .009,
    .416 -> .419), so a branch looks like a keyboard variant, not an older or newer build."""
    out = set()
    for _, name in strings_at(img, b"FGA"):
        parts = [p.strip() for p in name.split(".")]
        if len(parts) == 3 and len(parts[2]) == 3 and parts[2].isdigit():
            out.add(parts[2][0])
    return out


def isp_blank(img):
    return img[ISP_BLOCK[0]:ISP_BLOCK[1]] == b"\xff" * (ISP_BLOCK[1] - ISP_BLOCK[0])


def user_home():
    """home of the real user, also under sudo"""
    if sys.platform.startswith("linux") and os.environ.get("SUDO_USER"):
        import pwd
        return pwd.getpwnam(os.environ["SUDO_USER"]).pw_dir
    return os.path.expanduser("~")


def save_backup(img):
    name = time.strftime("itefix-backup-%Y%m%d-%H%M%S")
    path, n = os.path.join(user_home(), name + ".bin"), 1
    while os.path.exists(path):                       # never write over an older backup
        n += 1
        path = os.path.join(user_home(), f"{name}_{n}.bin")
    with open(path, "wb") as f:
        f.write(img)
    if sys.platform.startswith("linux") and os.environ.get("SUDO_UID"):
        os.chown(path, int(os.environ["SUDO_UID"]), int(os.environ.get("SUDO_GID", os.environ["SUDO_UID"])))
    return path


def fetch(url):
    import urllib.request
    req = urllib.request.Request(url, headers={"User-Agent": f"itefix/{VERSION}"})
    with urllib.request.urlopen(req, timeout=60) as r:
        return r.read()


def repo_dump_for(img, model, get=fetch, slot=0):
    """pick a clean firmware for this chip from firmware/index.json on GitHub.
    same model, same version branch as the chip, same slot table place, and the bootloader + ISP block
    of the file must match the chip (ASUS changed the bootloader between some versions), newest first.
    official images without an ISP block (GA503) are compared on the bootloader only, _plan checks the rest."""
    import json
    import re
    try:
        index = json.loads(get(FW_BASE + "index.json"))
    except Exception as e:
        say(f"  could not download the firmware list ({e}). check the internet connection.")
        return None, None
    models = {e["model"].upper() for e in index}
    want = model.upper() if model and model.upper() in models else None
    if not want:
        tokens = set(re.split(r"[^A-Z0-9]+", model_name().upper()))
        want = next((m for m in sorted(models, key=len, reverse=True) if m in tokens), None)
    if not want:
        return None, None
    boot = hashlib.sha256(img[:0x2000]).hexdigest()
    field = "app_" + "ab"[slot]                # the copy we are going to write has to be clean in the file
    cands = [e for e in index if e["model"].upper() == want and e.get(field, "OK") == "OK"]
    branches = chip_branches(img)
    if len(branches) > 1:                     # a leak can turn .009 into .409 (0x30 | 0x04)
        say("  your chip has firmware names from more than one branch (." + "xx, .".join(sorted(branches)) +
            "xx), maybe a leaked bit in a name. not guessing.")
        return None, None
    if branches:
        other = [e for e in cands if e["version"][0] not in branches]
        cands = [e for e in cands if e["version"][0] in branches]
        if other and not cands:
            say(f"  the repo has {want} only as " + ", ".join("." + e["version"] for e in other) +
                f", your chip runs .{'/'.join(sorted(branches))}xx. that's another branch (most likely another "
                "keyboard variant), not using it")
    else:
        cands = [e for e in cands if e.get("boot_sha256") == boot]
        if len({e["version"][0] for e in cands}) > 1:
            say("  can't read which firmware branch your chip runs, and the repo has more than one. not guessing.")
            return None, None
    cands.sort(key=lambda e: (e.get("boot_sha256") != boot, -int(e["version"])))
    mine = find_descriptor(img)
    for entry in cands:
        say(f"  trying {entry['model']} firmware .{entry['version']} ({entry.get('source', '')}) ...")
        try:
            data = get(FW_BASE + entry["file"])
        except Exception as e:
            say(f"    download failed ({e})")
            continue
        if hashlib.sha256(data).hexdigest() != entry["sha256"]:
            say("    downloaded file is damaged (sha256 mismatch), skipping")
            continue
        ref, _ = load_image_bytes(data)
        theirs = find_descriptor(ref)
        if not mine or not theirs or theirs["offset"] != mine["offset"]:
            say("    its slot table is somewhere else than on your chip, skipping")
            continue
        protected = list(range(0, 0x2000, SECTOR))
        if not isp_blank(ref):                # official GA503 images come without the ISP block
            protected += list(range(*ISP_BLOCK, SECTOR))
        bad = [o for o in protected
               if (c := leak_class(img[o:o + SECTOR], ref[o:o + SECTOR])) and c[0] == "other"]
        if bad:
            say("    its bootloader is a different build than the one on your chip, skipping")
            continue
        say("    bootloader matches your chip, using this one")
        return data, entry
    return None, None


def run_fix(chip, yes, get=fetch, backup=True, ask=input, progress=None, facts=None):
    """progress(done, total) after every written sector. facts (a dict) gets what the window shows:
    backup, model, version, jobs [(slot, "repo"|"own")], and why ("no-clean"|"layout") before those stops"""
    facts = {} if facts is None else facts
    say("== step 1: reading your keyboard chip (nothing is written yet)")
    img = chip.read_range(0, CHIP_SIZE)
    again = chip.read_range(0, CHIP_SIZE)
    if img != again:
        say("  two reads gave different data, some cells are really weak. using the first read.")
    if backup:
        facts["backup"] = save_backup(img)
        say(f"  backup saved: {facts['backup']}  (keep it, it's a copy of your chip)")
    d = describe(img, "your chip")
    if not d:
        facts["why"] = "layout"
        die("this keyboard chip has a layout itefix doesn't know (for example ITE8259 on the 2025 Flow Z13). "
            "nothing was written. please open an issue with the text above.", 4)
    model, version = chip_firmware(img)
    facts["model"], facts["version"] = model, version

    say("== step 2: choosing what to write")
    # every broken copy gets repaired if there is a clean one for it. the bootloaders differ: some start
    # the other copy when one is broken (GA402XZ #9, GU603VV #11), some stay stuck until A is whole
    # again, even with B fine and selected in the table (G713QR #4, ProArt P16 #3)
    first = d["select"] & 1
    order = (first, 1 - first)
    state = [slot_state(img, s) for s in d["slots"]]
    jobs, missing = [], []
    for i in order:
        if state[i] != "bad":
            continue
        say(f"  your app {'AB'[i]} is damaged. looking for a clean one for {model or 'your model'} in the repo ...")
        data, entry = repo_dump_for(img, model, get, slot=i)
        if data is None:
            missing.append(i)
            continue
        ref, _ = load_image_bytes(data)
        if not find_descriptor(ref):
            die("the downloaded dump has an unknown layout, refusing.", 4)
        if entry["version"] != version:
            say(f"  your chip has firmware .{version}, this file is .{entry['version']}. app {'AB'[i]} will be written over.")
        jobs.append((i, ref))                 # verified file: same model and branch, bootloader matches
        facts["source_model"] = entry["model"]
    if not jobs:
        good = [i for i in order if state[i] == "ok"]
        if not good:
            facts["why"] = "no-clean"
            die(f"no clean dump for {model or 'this model'} yet. nothing was written. open an issue on "
                f"https://github.com/{REPO} with the text above, maybe someone can share one.", 4)
        i = good[0]
        if missing:
            say(f"  nothing clean in the repo for app {', '.join('AB'[k] for k in missing)}. your own app {'AB'[i]} "
                "is fine, writing that one fresh instead. on some laptops the chip stays stuck while one copy is "
                "broken (#3, #4), then this won't help: open an issue with the text above.")
        else:
            say(f"  your own firmware (app {'AB'[i]}) is still readable and its checksum is fine. writing it back "
                "fresh, that's exactly what fixed the first laptop.")
        jobs = [(i, img)]
    elif missing:
        say(f"  app {', '.join('AB'[k] for k in missing)} stays as it is, nothing clean for it in the repo.")

    facts["jobs"] = [("AB"[i], "own" if ref is img else "repo") for i, ref in jobs]
    plans = []
    for i, ref in jobs:
        chip.writable = set(slot_sectors(d["slots"][i]))
        plans.append((i, ref, _plan(chip, ref, d, "AB"[i], allow_changes=ref is not img)))
    if not yes:
        total = sum(len(p[2]) for p in plans)
        say(f"\nabout to rewrite app {' and '.join('AB'[p[0]] for p in plans)} of the keyboard firmware "
            f"({total} small blocks, under a minute).")
        say("keep the laptop on the charger and don't close the lid.")
        if ask("type YES and press Enter to continue: ").strip() != "YES":
            die("cancelled, nothing was written")
    say("== step 3: writing")
    total, done = sum(len(p[2]) for p in plans), 0
    for i, ref, sectors in plans:
        chip.writable = set(slot_sectors(d["slots"][i]))
        say(f"  app {'AB'[i]}")
        rc = _write(chip, ref, sectors, progress and (lambda k, n, base=done: progress(base + k, total)))
        done += len(sectors)
        if rc:
            break
    if rc == 0:
        say("\nDONE. now either wait up to 10 minutes, or shut the laptop down completely and turn it on again.")
        say("if the keyboard works after that, it's fixed.")
        if model and all(ref is img for _, ref in jobs):     # written from its own firmware, not from a repo file
            say(f"if your model ({model}) is not in https://github.com/{REPO}/tree/main/firmware yet, please share "
                "your backup file there (open an issue, 'share a dump'). it helps the next person.")
    return rc


def load_image_bytes(data):
    if data[:len(FGA_HEADER)] == FGA_HEADER:
        data = data[0x100:]
    return data + b"\xff" * (CHIP_SIZE - len(data)), "dump"


def double_click_mode(devices=None, chip=None, get=fetch, inp=input, backup=True):
    """itefix.exe started with a double click: no terminal knowledge needed. checks, explains, runs the
    normal fix (which still asks for YES) and never closes the window by itself, so the text can be read."""
    rc = 1
    try:
        say(f"itefix {VERSION}: repairs the built-in keyboard of ASUS ROG laptops stuck in \"ITE Upgrade Mode\".")
        say("you need a USB keyboard plugged in (you'll have to type), and keep the charger in.\n")
        say("checking the keyboard controller ...")
        devs = find_devices() if devices is None else devices
        state = controller_state(devs)
        if state == "stuck":
            say("  it's stuck in ITE Upgrade Mode (048D:89DB). that's exactly what this program fixes.\n")
            rc = run_fix(chip or Chip(), yes=False, get=get, backup=backup, ask=inp)
            if rc == 0:
                say("\non Windows a normal Shut down doesn't really turn things off (Fast Startup). hold Shift")
                say("while you click Shut down, wait 30 seconds, then turn the laptop on.")
        elif state == "unreachable":
            say("  it shows up as 048D:89DB \"ITE Upgrade Mode\", but without the part this program talks to")
            say("  (no feature reports). nothing was written.")
            rc = 1
        elif state == "normal":
            say("  it works normally right now. nothing to fix.")
            say("  if the keyboard still doesn't type, it's something else (the keys, the cable inside, settings).")
            say("  this program can't help with that.")
            rc = 0
        else:
            say("  keyboard controller not found, neither working nor stuck. this program only helps ASUS ROG")
            say("  laptops whose keyboard chip shows up as 048D:89DB \"ITE Upgrade Mode\" (in Device Manager:")
            say("  HID\\VID_048D&PID_89DB). if you see that there, open an issue with the text in this window.")
            rc = 1
    except SystemExit as e:
        if isinstance(e.code, str):
            say(f"\n{e.code}")
        rc = e.code if isinstance(e.code, int) else 1
    except Exception:
        import traceback
        say("\nsomething went wrong:\n" + traceback.format_exc())
        rc = 1
    finally:
        if rc:
            say(f"\nif you're stuck: copy everything in this window and open an issue, I'll help:")
            say(f"  https://github.com/{REPO}/issues")
        try:
            inp("\npress Enter to close this window ")
        except EOFError:
            pass
    return rc


# ----------------------------------------------------------------------------- the window (itefix.exe)

UI = {
    "en": {
        "title": "itefix {version}",
        "checking_h": "Checking the keyboard controller…",
        "stuck_h": "The keyboard controller is stuck in update mode",
        "stuck_p": "itefix can repair this. It will read the controller firmware, save a backup copy, find the "
                   "matching firmware and ask for confirmation before writing anything. Connect the charger "
                   "before you continue.",
        "unreachable_h": "The keyboard controller cannot be accessed",
        "unreachable_p": "The controller is in update mode (ITE Upgrade Mode), but the interface itefix needs "
                         "is not available. No changes were made. Please report the problem and include the "
                         "details.",
        "normal_h": "The keyboard controller is working normally",
        "normal_p": "No repair is needed. If the keys still do not respond, the cause is elsewhere, for example "
                    "the keyboard itself or its internal cable. itefix cannot fix this.",
        "none_h": "Keyboard controller not found",
        "none_p": "itefix supports ASUS ROG laptops whose keyboard controller appears as ITE Upgrade Mode "
                  "(048D:89DB). If Device Manager lists this device, please report the problem.",
        "reading_h": "Reading the keyboard controller…",
        "reading_p": "No changes are being made. A backup copy of the firmware is saved first.",
        "confirm_t": "Write keyboard firmware?",
        "confirm_p": "The following will be written:",
        "confirm_warn": "This takes less than a minute. Keep the charger connected, do not close the lid and do "
                        "not turn off the computer until it is finished.",
        "src_repo": "Copy {slot}: verified firmware for {model} from the itefix repository",
        "src_own": "Copy {slot}: the intact copy from this controller, written again",
        "writing_h": "Writing firmware…",
        "writing_p": "Do not turn off the computer or close the lid.",
        "done_h": "Firmware written successfully",
        "done_p": "To finish, shut down the computer completely: hold Shift while you click Shut down, wait 30 "
                  "seconds, then turn the computer on again. If the keyboard responds, the repair was "
                  "successful.\n\nKeep the backup copy of the firmware: {backup}",
        "cancelled_p": "Canceled. No changes were made.",
        "noclean_h": "No changes were made",
        "noclean_p": "No verified firmware for this laptop is available yet. Please report the problem and "
                     "attach the backup file as a ZIP archive:\n{backup}",
        "failed_h": "Some blocks could not be written",
        "failed_p": "No data was lost and update mode is still available. Click Try again. The backup made "
                    "before writing is saved here: {backup}",
        "changed_h": "Unexpected change detected",
        "changed_p": "Do not turn off the computer. Report the problem immediately and include the details.",
        "error_h": "An error occurred",
        "error_p": "The details describe what happened. Please report the problem and include them.",
        "offline_h": "Could not download the firmware",
        "offline_p": "itefix downloads verified firmware from GitHub (raw.githubusercontent.com) and could not "
                     "connect. No changes were made. Check your internet connection or try another network, "
                     "then click Try again.",
        "btn_fix": "Repair keyboard",
        "btn_again": "Check again",
        "btn_retry": "Try again",
        "btn_close": "Close",
        "btn_write": "Write",
        "btn_cancel": "Cancel",
        "btn_copy": "Copy details",
        "btn_issue": "Report a problem",
        "details": "Details",
        "busy_close": "The firmware is being written. Please wait until it is finished. If you close itefix "
                      "now, the controller will be left partially written and the repair will have to be run "
                      "again.",
        "copied": "Copied",
    },
    "ru": {
        "title": "itefix {version}",
        "checking_h": "Проверка контроллера клавиатуры…",
        "stuck_h": "Контроллер клавиатуры находится в режиме обновления",
        "stuck_p": "itefix может это исправить. Программа прочитает прошивку контроллера, сохранит резервную "
                   "копию, найдёт подходящую прошивку и запросит подтверждение перед записью. Перед "
                   "продолжением подключите зарядное устройство.",
        "unreachable_h": "Нет доступа к контроллеру клавиатуры",
        "unreachable_p": "Контроллер находится в режиме обновления (ITE Upgrade Mode), но нужный itefix "
                         "интерфейс недоступен. Изменения не вносились. Сообщите о проблеме и приложите "
                         "сведения из раздела «Подробности».",
        "normal_h": "Контроллер клавиатуры работает нормально",
        "normal_p": "Исправление не требуется. Если клавиши по-прежнему не реагируют, причина в другом, "
                    "например в самой клавиатуре или её шлейфе. itefix не может это исправить.",
        "none_h": "Контроллер клавиатуры не найден",
        "none_p": "itefix поддерживает ноутбуки ASUS ROG, контроллер клавиатуры которых отображается как ITE "
                  "Upgrade Mode (048D:89DB). Если это устройство есть в диспетчере устройств, сообщите о "
                  "проблеме.",
        "reading_h": "Чтение контроллера клавиатуры…",
        "reading_p": "Изменения не вносятся. Сначала сохраняется резервная копия прошивки.",
        "confirm_t": "Записать прошивку клавиатуры?",
        "confirm_p": "Будет записано:",
        "confirm_warn": "Это займёт меньше минуты. Не отключайте зарядное устройство, не закрывайте крышку и не "
                        "выключайте компьютер до завершения.",
        "src_repo": "Копия {slot}: проверенная прошивка для {model} из репозитория itefix",
        "src_own": "Копия {slot}: исправная копия с этого контроллера, записанная повторно",
        "writing_h": "Запись прошивки…",
        "writing_p": "Не выключайте компьютер и не закрывайте крышку.",
        "done_h": "Прошивка успешно записана",
        "done_p": "Чтобы завершить, полностью выключите компьютер: удерживайте Shift и нажмите «Завершение "
                  "работы», подождите 30 секунд и включите компьютер снова. Если клавиатура работает, "
                  "исправление прошло успешно.\n\nСохраните резервную копию прошивки: {backup}",
        "cancelled_p": "Отменено. Изменения не вносились.",
        "noclean_h": "Изменения не вносились",
        "noclean_p": "Проверенной прошивки для этого ноутбука пока нет. Сообщите о проблеме и приложите файл "
                     "резервной копии в ZIP-архиве:\n{backup}",
        "failed_h": "Не удалось записать часть блоков",
        "failed_p": "Данные не потеряны, режим обновления по-прежнему доступен. Нажмите «Повторить». Резервная "
                    "копия, сделанная до записи: {backup}",
        "changed_h": "Обнаружено непредвиденное изменение",
        "changed_p": "Не выключайте компьютер. Немедленно сообщите о проблеме и приложите сведения из раздела "
                     "«Подробности».",
        "error_h": "Произошла ошибка",
        "error_p": "В разделе «Подробности» описано, что произошло. Сообщите о проблеме и приложите эти "
                   "сведения.",
        "offline_h": "Не удалось загрузить прошивку",
        "offline_p": "itefix загружает проверенную прошивку с GitHub (raw.githubusercontent.com), но "
                     "подключиться не удалось. Изменения не вносились. Проверьте подключение к интернету или "
                     "попробуйте другую сеть, затем нажмите «Повторить».",
        "btn_fix": "Исправить клавиатуру",
        "btn_again": "Проверить снова",
        "btn_retry": "Повторить",
        "btn_close": "Закрыть",
        "btn_write": "Записать",
        "btn_cancel": "Отмена",
        "btn_copy": "Копировать сведения",
        "btn_issue": "Сообщить о проблеме",
        "details": "Подробности",
        "busy_close": "Идёт запись прошивки. Дождитесь завершения. Если закрыть itefix сейчас, контроллер "
                      "останется записанным частично и исправление придётся запустить снова.",
        "copied": "Скопировано",
    },
    "es": {
        "title": "itefix {version}",
        "checking_h": "Comprobando el controlador del teclado…",
        "stuck_h": "El controlador del teclado está bloqueado en modo de actualización",
        "stuck_p": "itefix puede solucionarlo. Leerá el firmware del controlador, guardará una copia de "
                   "seguridad, buscará el firmware correspondiente y pedirá confirmación antes de escribir. "
                   "Conecte el cargador antes de continuar.",
        "unreachable_h": "No se puede acceder al controlador del teclado",
        "unreachable_p": "El controlador está en modo de actualización (ITE Upgrade Mode), pero la interfaz que "
                         "necesita itefix no está disponible. No se realizó ningún cambio. Informe del problema "
                         "e incluya los detalles.",
        "normal_h": "El controlador del teclado funciona correctamente",
        "normal_p": "No es necesaria ninguna reparación. Si las teclas siguen sin responder, la causa es otra, "
                    "por ejemplo el propio teclado o su cable interno. itefix no puede solucionarlo.",
        "none_h": "No se encontró el controlador del teclado",
        "none_p": "itefix es compatible con portátiles ASUS ROG cuyo controlador de teclado aparece como ITE "
                  "Upgrade Mode (048D:89DB). Si el Administrador de dispositivos muestra este dispositivo, "
                  "informe del problema.",
        "reading_h": "Leyendo el controlador del teclado…",
        "reading_p": "No se está realizando ningún cambio. Primero se guarda una copia de seguridad del "
                     "firmware.",
        "confirm_t": "¿Escribir el firmware del teclado?",
        "confirm_p": "Se escribirá lo siguiente:",
        "confirm_warn": "Tardará menos de un minuto. Mantenga el cargador conectado, no cierre la tapa y no "
                        "apague el equipo hasta que termine.",
        "src_repo": "Copia {slot}: firmware verificado para {model} del repositorio de itefix",
        "src_own": "Copia {slot}: la copia intacta de este controlador, escrita de nuevo",
        "writing_h": "Escribiendo el firmware…",
        "writing_p": "No apague el equipo ni cierre la tapa.",
        "done_h": "El firmware se escribió correctamente",
        "done_p": "Para terminar, apague el equipo por completo: mantenga presionada la tecla Shift mientras "
                  "hace clic en Apagar, espere 30 segundos y vuelva a encenderlo. Si el teclado responde, la "
                  "reparación se realizó correctamente.\n\nConserve la copia de seguridad del firmware: {backup}",
        "cancelled_p": "Cancelado. No se realizó ningún cambio.",
        "noclean_h": "No se realizó ningún cambio",
        "noclean_p": "Todavía no hay firmware verificado para este portátil. Informe del problema y adjunte la "
                     "copia de seguridad en un archivo ZIP:\n{backup}",
        "failed_h": "No se pudieron escribir algunos bloques",
        "failed_p": "No se perdieron datos y el modo de actualización sigue disponible. Haga clic en "
                    "Reintentar. La copia de seguridad creada antes de escribir está aquí: {backup}",
        "changed_h": "Se detectó un cambio inesperado",
        "changed_p": "No apague el equipo. Informe del problema de inmediato e incluya los detalles.",
        "error_h": "Se produjo un error",
        "error_p": "Los detalles describen lo que ocurrió. Informe del problema e inclúyalos.",
        "offline_h": "No se pudo descargar el firmware",
        "offline_p": "itefix descarga el firmware verificado desde GitHub (raw.githubusercontent.com) y no pudo "
                     "conectarse. No se realizó ningún cambio. Compruebe la conexión a Internet o pruebe con "
                     "otra red y haga clic en Reintentar.",
        "btn_fix": "Reparar teclado",
        "btn_again": "Volver a comprobar",
        "btn_retry": "Reintentar",
        "btn_close": "Cerrar",
        "btn_write": "Escribir",
        "btn_cancel": "Cancelar",
        "btn_copy": "Copiar detalles",
        "btn_issue": "Informar de un problema",
        "details": "Detalles",
        "busy_close": "Se está escribiendo el firmware. Espere a que termine. Si cierra itefix ahora, el "
                      "controlador quedará escrito a medias y tendrá que volver a ejecutar la reparación.",
        "copied": "Copiado",
    },
    "pt": {
        "title": "itefix {version}",
        "checking_h": "Verificando o controlador do teclado…",
        "stuck_h": "O controlador do teclado está preso no modo de atualização",
        "stuck_p": "O itefix pode corrigir isso. Ele vai ler o firmware do controlador, salvar uma cópia de "
                   "segurança, encontrar o firmware correspondente e pedir confirmação antes de gravar. Conecte "
                   "o carregador antes de continuar.",
        "unreachable_h": "Não é possível acessar o controlador do teclado",
        "unreachable_p": "O controlador está no modo de atualização (ITE Upgrade Mode), mas a interface "
                         "necessária para o itefix não está disponível. Nenhuma alteração foi feita. Relate o "
                         "problema e inclua os detalhes.",
        "normal_h": "O controlador do teclado está funcionando normalmente",
        "normal_p": "Nenhum reparo é necessário. Se as teclas continuarem sem responder, a causa é outra, por "
                    "exemplo o próprio teclado ou o cabo interno. O itefix não pode corrigir isso.",
        "none_h": "Controlador do teclado não encontrado",
        "none_p": "O itefix é compatível com notebooks ASUS ROG cujo controlador de teclado aparece como ITE "
                  "Upgrade Mode (048D:89DB). Se o Gerenciador de Dispositivos mostrar esse dispositivo, relate "
                  "o problema.",
        "reading_h": "Lendo o controlador do teclado…",
        "reading_p": "Nenhuma alteração está sendo feita. Primeiro é salva uma cópia de segurança do firmware.",
        "confirm_t": "Gravar o firmware do teclado?",
        "confirm_p": "Será gravado:",
        "confirm_warn": "Isso leva menos de um minuto. Mantenha o carregador conectado, não feche a tampa e não "
                        "desligue o computador até terminar.",
        "src_repo": "Cópia {slot}: firmware verificado para {model} do repositório do itefix",
        "src_own": "Cópia {slot}: a cópia intacta deste controlador, gravada novamente",
        "writing_h": "Gravando o firmware…",
        "writing_p": "Não desligue o computador nem feche a tampa.",
        "done_h": "Firmware gravado com sucesso",
        "done_p": "Para concluir, desligue o computador por completo: mantenha a tecla Shift pressionada "
                  "enquanto clica em Desligar, aguarde 30 segundos e ligue o computador novamente. Se o teclado "
                  "responder, o reparo foi bem-sucedido.\n\nGuarde a cópia de segurança do firmware: {backup}",
        "cancelled_p": "Cancelado. Nenhuma alteração foi feita.",
        "noclean_h": "Nenhuma alteração foi feita",
        "noclean_p": "Ainda não há firmware verificado para este notebook. Relate o problema e anexe a cópia de "
                     "segurança em um arquivo ZIP:\n{backup}",
        "failed_h": "Não foi possível gravar alguns blocos",
        "failed_p": "Nenhum dado foi perdido e o modo de atualização continua disponível. Clique em Tentar "
                    "novamente. A cópia de segurança feita antes da gravação está aqui: {backup}",
        "changed_h": "Alteração inesperada detectada",
        "changed_p": "Não desligue o computador. Relate o problema imediatamente e inclua os detalhes.",
        "error_h": "Ocorreu um erro",
        "error_p": "Os detalhes descrevem o que aconteceu. Relate o problema e inclua-os.",
        "offline_h": "Não foi possível baixar o firmware",
        "offline_p": "O itefix baixa o firmware verificado do GitHub (raw.githubusercontent.com) e não "
                     "conseguiu se conectar. Nenhuma alteração foi feita. Verifique a conexão com a internet ou "
                     "tente outra rede e clique em Tentar novamente.",
        "btn_fix": "Reparar teclado",
        "btn_again": "Verificar novamente",
        "btn_retry": "Tentar novamente",
        "btn_close": "Fechar",
        "btn_write": "Gravar",
        "btn_cancel": "Cancelar",
        "btn_copy": "Copiar detalhes",
        "btn_issue": "Relatar um problema",
        "details": "Detalhes",
        "busy_close": "O firmware está sendo gravado. Aguarde até terminar. Se você fechar o itefix agora, o "
                      "controlador ficará gravado pela metade e o reparo precisará ser executado novamente.",
        "copied": "Copiado",
    },
    "zh": {
        "title": "itefix {version}",
        "checking_h": "正在检查键盘控制器…",
        "stuck_h": "键盘控制器处于升级模式",
        "stuck_p": "itefix 可以修复此问题。程序将读取控制器固件、保存备份、查找匹配的固件，并在写入前请求确认。继续之前，请连接充电器。",
        "unreachable_h": "无法访问键盘控制器",
        "unreachable_p": "控制器处于升级模式（ITE Upgrade Mode），但 itefix 所需的接口不可用。未进行任何更改。请报告此问题并附上详细信息。",
        "normal_h": "键盘控制器工作正常",
        "normal_p": "无需修复。如果按键仍无反应，原因可能在其他地方，例如键盘本身或内部排线。itefix 无法修复此类问题。",
        "none_h": "未找到键盘控制器",
        "none_p": "itefix 支持键盘控制器显示为 ITE Upgrade Mode (048D:89DB) 的华硕 ROG 笔记本电脑。如果设备管理器中有此设备，请报告此问题。",
        "reading_h": "正在读取键盘控制器…",
        "reading_p": "当前不会进行任何更改。程序会先保存固件备份。",
        "confirm_t": "写入键盘固件？",
        "confirm_p": "将写入以下内容：",
        "confirm_warn": "此过程不到一分钟。完成之前，请保持充电器连接，不要合上屏幕，也不要关闭计算机。",
        "src_repo": "副本 {slot}：来自 itefix 仓库、经过验证的 {model} 固件",
        "src_own": "副本 {slot}：此控制器上完好的副本，重新写入",
        "writing_h": "正在写入固件…",
        "writing_p": "请勿关闭计算机或合上屏幕。",
        "done_h": "固件写入成功",
        "done_p": "最后一步，请完全关闭计算机：按住 Shift 键的同时点击“关机”，等待 30 秒后重新开机。如果键盘可以使用，说明修复成功。\n\n请妥善保存固件备份：{backup}",
        "cancelled_p": "已取消。未进行任何更改。",
        "noclean_h": "未进行任何更改",
        "noclean_p": "暂时没有适用于此笔记本电脑的已验证固件。请报告此问题，并将备份文件打包为 ZIP 后附上：\n{backup}",
        "failed_h": "部分数据块未能写入",
        "failed_p": "没有丢失任何数据，升级模式仍然可用。请点击“重试”。写入前创建的备份位于：{backup}",
        "changed_h": "检测到意外更改",
        "changed_p": "请勿关闭计算机。请立即报告此问题并附上详细信息。",
        "error_h": "发生错误",
        "error_p": "详细信息中说明了发生的情况。请报告此问题并附上这些信息。",
        "offline_h": "无法下载固件",
        "offline_p": "itefix 需要从 "
                     "GitHub（raw.githubusercontent.com）下载已验证的固件，但无法连接。未进行任何更改。请检查网络连接或尝试其他网络，然后点击“重试”。",
        "btn_fix": "修复键盘",
        "btn_again": "重新检查",
        "btn_retry": "重试",
        "btn_close": "关闭",
        "btn_write": "写入",
        "btn_cancel": "取消",
        "btn_copy": "复制详细信息",
        "btn_issue": "报告问题",
        "details": "详细信息",
        "busy_close": "正在写入固件。请等待完成。如果现在关闭 itefix，控制器将只写入一部分，需要重新运行修复。",
        "copied": "已复制",
    },
}

def detect_lang():
    """ITEFIX_LANG, else the Windows display language, else LANG. anything not translated is English"""
    code = os.environ.get("ITEFIX_LANG", "")
    if not code and sys.platform == "win32":
        try:
            import ctypes
            prim = ctypes.windll.kernel32.GetUserDefaultUILanguage() & 0x3FF
            code = {0x09: "en", 0x19: "ru", 0x0A: "es", 0x16: "pt", 0x04: "zh"}.get(prim, "en")
        except Exception:
            code = "en"
    if not code:
        code = os.environ.get("LC_ALL") or os.environ.get("LC_MESSAGES") or os.environ.get("LANG") or "en"
    code = code.lower()[:2]
    return code if code in UI else "en"


class Flow:
    """what the window does, without the window: check the controller, fix it with a Write click instead of
    typing YES. on(event, **info) gets "state" (state=...), "progress" (done, total) and "result"
    (outcome, text, facts). confirm(facts) -> True only when the user clicked Write"""

    def __init__(self, devices=None, chip=None, get=fetch, backup=True, on=None, confirm=None):
        self.devices, self.chip, self.get, self.backup = devices, chip, get, backup
        self.on = on or (lambda ev, **info: None)
        self.confirm = confirm or (lambda facts: False)
        self.facts = {}

    VERDICT = {"stuck": "Result: the controller is in ITE Upgrade Mode (048D:89DB) and can be repaired.",
               "unreachable": "Result: 048D:89DB found without feature reports. itefix cannot access it.",
               "normal": "Result: the controller works normally (ASUS N-KEY). No repair is needed.",
               "none": "Result: no ASUS N-KEY or 048D:89DB device found."}

    def check(self):
        devs = find_devices() if self.devices is None else self.devices
        state = controller_state(devs)
        say("Checking the keyboard controller...")
        for vid, pid, path, name in devs:
            say(f"  {vid:04x}:{pid:04x}  {name}")
        say(f"  {self.VERDICT[state]}")
        self.on("state", state=state)
        return state

    def fix(self):
        self.facts, answers, text = {}, [], ""

        def ask(prompt=""):
            answers.append(bool(self.confirm(self.facts)))
            if answers[-1]:
                self.on("state", state="writing")
            return "YES" if answers[-1] else ""

        def get(url):
            try:
                return self.get(url)
            except Exception:
                self.facts["offline"] = True
                raise

        self.on("state", state="reading")
        try:
            rc = run_fix(self.chip or Chip(), yes=False, get=get, backup=self.backup, ask=ask,
                         progress=lambda done, total: self.on("progress", done=done, total=total), facts=self.facts)
            outcome = {0: "done", 5: "failed", 6: "changed"}.get(rc, "error")
        except SystemExit as e:
            if answers and not answers[-1]:
                outcome = "cancelled"
            elif self.facts.get("why") == "no-clean":
                outcome = "offline" if self.facts.get("offline") else "no-clean"
            else:
                outcome, text = "error", e.code if isinstance(e.code, str) else ""
        except Exception:
            import traceback
            outcome, text = "error", traceback.format_exc()
        self.on("result", outcome=outcome, text=text, facts=self.facts)
        return outcome


class _QueueWriter:
    """print() and die() of the worker go into the Details box"""

    def __init__(self, q):
        self.q = q

    def write(self, s):
        if s:
            self.q.put(("log", s))
        return len(s)

    def flush(self):
        pass


class Window:
    """itefix.exe: one window. checks by itself, one button, a Write click before anything is written"""
    RED, GREEN, GREY, BLUE = "#c42b1c", "#0f7b0f", "#8a8886", "#005fb8"

    def __init__(self, flow_factory, lang, confirm=None, capture=True):
        import tkinter as tk
        from tkinter import ttk, font
        import queue
        self.tk, self.ttk = tk, ttk
        self.flow_factory, self.t, self.auto_confirm = flow_factory, UI[lang], confirm
        self.q = queue.Queue()
        self.state = self.outcome = None
        self.details_open, self.facts, self.session = False, {}, {}
        self.dialog, self.auto_answer, self.fixing = None, None, None
        if sys.platform == "win32":
            try:
                import ctypes
                ctypes.windll.shcore.SetProcessDpiAwareness(1)        # sharp text on 150-200% laptop screens
            except Exception:
                pass
        self.root = root = tk.Tk()
        self.px = root.winfo_fpixels("1i") / 96
        root.title(self.t["title"].format(version=VERSION))
        root.protocol("WM_DELETE_WINDOW", self.on_close)
        self._icon()
        style = ttk.Style(root)
        if "vista" not in style.theme_names():
            style.theme_use("clam")
        base = font.nametofont("TkDefaultFont").actual()["family"]
        if sys.platform == "win32":
            base = "Microsoft YaHei UI" if lang == "zh" else "Segoe UI"
        self.f_body = font.Font(root, family=base, size=10)
        self.f_head = font.Font(root, family=base, size=14, weight="bold")
        self.f_mono = font.Font(root, family="Consolas" if sys.platform == "win32" else "TkFixedFont", size=9)
        style.configure("Big.TButton", font=font.Font(root, family=base, size=11), padding=(self.s(14), self.s(6)))
        style.configure("TButton", font=self.f_body)

        wrap = self.s(500)
        outer = ttk.Frame(root, padding=self.s(22))
        outer.grid(sticky="nsew")
        root.columnconfigure(0, weight=1)
        root.rowconfigure(0, weight=1)
        outer.columnconfigure(1, weight=1)
        self.dot = tk.Canvas(outer, width=self.s(18), height=self.s(18), highlightthickness=0,
                             bg=style.lookup("TFrame", "background"))
        self.dot.grid(row=0, column=0, sticky="n", pady=(self.s(7), 0), padx=(0, self.s(12)))
        self.heading, self.body = tk.StringVar(root), tk.StringVar(root)
        ttk.Label(outer, textvariable=self.heading, font=self.f_head, wraplength=wrap,
                  justify="left").grid(row=0, column=1, sticky="w")
        ttk.Label(outer, textvariable=self.body, font=self.f_body, wraplength=wrap,
                  justify="left").grid(row=1, column=1, sticky="w", pady=(self.s(8), self.s(18)))
        act = ttk.Frame(outer)
        act.grid(row=2, column=1, sticky="w")
        self.primary = ttk.Button(act, style="Big.TButton")
        self.primary.grid(row=0, column=0, sticky="w")
        self.bar = ttk.Progressbar(act, length=self.s(300), mode="indeterminate", maximum=100)
        ttk.Separator(outer).grid(row=3, column=0, columnspan=2, sticky="ew", pady=(self.s(22), self.s(10)))
        low = ttk.Frame(outer)
        low.grid(row=4, column=0, columnspan=2, sticky="ew")
        low.columnconfigure(1, weight=1)
        self.toggle = ttk.Button(low, command=self.toggle_details)
        self.toggle.grid(row=0, column=0, sticky="w")
        self.copy_btn = ttk.Button(low, text=self.t["btn_copy"], command=self.copy)
        self.copy_btn.grid(row=0, column=2, padx=(0, self.s(6)))
        ttk.Button(low, text=self.t["btn_issue"], command=self.open_issue).grid(row=0, column=3)
        self.details = ttk.Frame(outer)
        self.log = tk.Text(self.details, height=14, width=1, font=self.f_mono, wrap="word", state="disabled",
                           relief="flat", padx=self.s(8), pady=self.s(6))
        sb = ttk.Scrollbar(self.details, command=self.log.yview)
        self.log.configure(yscrollcommand=sb.set)
        self.log.grid(row=0, column=0, sticky="nsew")
        sb.grid(row=0, column=1, sticky="ns")
        self.details.columnconfigure(0, weight=1)
        self.details.rowconfigure(0, weight=1)
        outer.rowconfigure(5, weight=1)
        self._set_toggle()
        import platform
        self._log(f"itefix {VERSION}\nLaptop: {model_name()}\nSystem: {platform.platform()}\n\n")
        if capture:
            sys.stdout = sys.stderr = _QueueWriter(self.q)
        root.minsize(self.s(560), 0)
        self.poll_id = root.after(50, self._poll)

    def s(self, n):
        return int(n * self.px)

    def _icon(self):
        img = self.tk.PhotoImage(master=self.root, width=32, height=32)
        img.put(self.RED, to=(0, 4, 32, 28))
        for y in (8, 14):
            for x in range(3, 29, 6):
                img.put("#ffffff", to=(x, y, x + 4, y + 4))
        img.put("#ffffff", to=(8, 20, 24, 24))
        self.root.iconphoto(True, img)
        self._icon_img = img

    # ------------------------------------------------------------------ screens

    def show(self, state, text=None):
        t, tk = self.t, self.tk
        self.state = state
        heads = {"checking": "checking_h", "stuck": "stuck_h", "unreachable": "unreachable_h", "normal": "normal_h",
                 "none": "none_h", "reading": "reading_h", "writing": "writing_h", "done": "done_h",
                 "no-clean": "noclean_h", "failed": "failed_h", "changed": "changed_h", "error": "error_h",
                 "offline": "offline_h"}
        backup = self.session.get("backup") or self.facts.get("backup") or ""   # the first one: from before any write
        cut = ": \n\uff1a"
        bodies = {"stuck": t["stuck_p"], "unreachable": t["unreachable_p"], "normal": t["normal_p"],
                  "none": t["none_p"], "reading": t["reading_p"], "writing": t["writing_p"],
                  "done": t["done_p"].format(backup=backup).rstrip(cut),
                  "no-clean": t["noclean_p"].format(backup=backup).rstrip(cut),
                  "failed": t["failed_p"].format(backup=backup).rstrip(cut),
                  "changed": t["changed_p"], "error": t["error_p"], "offline": t["offline_p"]}
        self.heading.set(t[heads[state]])
        self.body.set(text if text is not None else bodies.get(state, ""))
        color = {"stuck": self.RED, "normal": self.GREEN, "done": self.GREEN, "no-clean": self.RED,
                 "failed": self.RED, "changed": self.RED, "error": self.RED, "offline": self.RED}.get(state, self.GREY)
        if state in ("checking", "reading", "writing"):
            color = self.BLUE
        self.dot.delete("all")
        self.dot.create_oval(1, 1, self.s(17), self.s(17), fill=color, outline=color)
        buttons = {"stuck": ("btn_fix", self.fix), "unreachable": ("btn_again", self.check),
                   "normal": ("btn_again", self.check), "none": ("btn_again", self.check),
                   "done": ("btn_close", self.close), "no-clean": ("btn_issue", self.open_issue),
                   "failed": ("btn_retry", self.fix), "changed": ("btn_issue", self.open_issue),
                   "offline": ("btn_retry", self.fix),
                   "error": ("btn_again", self.check)}
        if state in buttons:
            key, cmd = buttons[state]
            self.primary.configure(text=t[key], command=cmd, state="normal")
            self.primary.grid()
            self.bar.stop()
            self.bar.grid_remove()
        else:
            self.primary.grid_remove()
            self.bar.configure(mode="indeterminate" if state != "writing" else "determinate", value=0)
            self.bar.grid(row=0, column=0, sticky="w", pady=(self.s(6), self.s(6)))
            if state != "writing":
                self.bar.start(12)
            else:
                self.bar.stop()
        if state in ("unreachable", "changed", "error") and not self.details_open:
            self.toggle_details()

    @property
    def busy(self):
        return self.state == "writing"

    # ------------------------------------------------------------------ actions

    def start(self):
        self.check()

    def check(self):
        self.show("checking")
        self._run("check")

    def fix(self):
        if self.fixing is not None and self.fixing.is_alive():   # a double click on the button: one fix only
            return
        self.outcome = None
        self.show("reading")
        self.fixing = self._run("fix")

    def _run(self, what):
        """the worker only gets the queue, never the window: tk objects must not be touched (or freed)
        outside the main thread"""
        import threading
        q, auto = self.q, self.auto_confirm
        flow = self.flow_factory()
        flow.on = lambda ev, **info: q.put(("ev", ev, info))

        def confirm(facts):
            if auto:
                return auto(facts)
            done, box = threading.Event(), {}
            q.put(("confirm", facts, done, box))
            done.wait()
            return box.get("ok", False)
        flow.confirm = confirm

        def work():
            try:
                getattr(flow, what)()
            except BaseException:
                import traceback
                q.put(("ev", "result", {"outcome": "error", "text": traceback.format_exc(), "facts": {}}))
        th = threading.Thread(target=work, daemon=True)
        th.start()
        return th

    def _ask(self, facts, done, box):
        """the Write / Cancel dialog. closing it or Escape is Cancel"""
        tk, ttk, t = self.tk, self.ttk, self.t
        d = tk.Toplevel(self.root)
        d.title(t["confirm_t"])
        d.transient(self.root)
        d.resizable(False, False)
        f = ttk.Frame(d, padding=self.s(22))
        f.grid()
        ttk.Label(f, text=t["confirm_t"], font=self.f_head).grid(row=0, column=0, sticky="w")
        model = facts.get("source_model") or facts.get("model") or "?"
        lines = [t["src_repo" if src == "repo" else "src_own"].format(slot=slot, model=model)
                 for slot, src in facts.get("jobs", [])]
        text = t["confirm_p"] + "\n" + "\n".join("  • " + x for x in lines) + "\n\n" + t["confirm_warn"]
        ttk.Label(f, text=text, font=self.f_body, wraplength=self.s(440), justify="left").grid(
            row=1, column=0, sticky="w", pady=(self.s(10), self.s(18)))
        row = ttk.Frame(f)
        row.grid(row=2, column=0, sticky="e")

        def answer(ok):
            if box:
                return
            box["ok"] = ok
            if ok:
                self.state = "writing"                    # from this click on the window refuses to close
            done.set()
            d.grab_release()
            d.destroy()
        self.write_btn = ttk.Button(row, text=t["btn_write"], style="Big.TButton", command=lambda: answer(True))
        self.write_btn.grid(row=0, column=0)
        ttk.Button(row, text=t["btn_cancel"], style="Big.TButton",
                   command=lambda: answer(False)).grid(row=0, column=1, padx=(self.s(8), 0))
        self.cancel_dialog = lambda: answer(False)
        d.protocol("WM_DELETE_WINDOW", self.cancel_dialog)
        d.bind("<Escape>", lambda e: self.cancel_dialog())
        d.update_idletasks()
        x = self.root.winfo_rootx() + (self.root.winfo_width() - d.winfo_reqwidth()) // 2
        y = self.root.winfo_rooty() + self.s(40)
        d.geometry(f"+{max(x, 0)}+{max(y, 0)}")
        d.grab_set()
        self.dialog = d
        if self.auto_answer is not None:                    # screenshots: let the dialog be seen, then answer
            self.root.after(self.auto_answer[1], lambda: answer(self.auto_answer[0]))

    def on_close(self):
        if self.busy:
            self.warn(self.t["busy_close"])
            return
        if self.dialog is not None and self.dialog.winfo_exists():
            self.cancel_dialog()                              # an open Write dialog counts as Cancel
        self.close()

    def close(self):
        self.bar.stop()
        if self.poll_id:
            self.root.after_cancel(self.poll_id)
        self.root.destroy()

    def warn(self, text):
        from tkinter import messagebox
        messagebox.showwarning(self.t["title"].format(version=VERSION), text, parent=self.root)

    def toggle_details(self):
        self.details_open = not self.details_open
        if self.details_open:
            self.details.grid(row=5, column=0, columnspan=2, sticky="nsew", pady=(self.s(10), 0))
        else:
            self.details.grid_remove()
        self._set_toggle()

    def _set_toggle(self):
        self.toggle.configure(text=("▾ " if self.details_open else "▸ ") + self.t["details"])

    def log_text(self):
        return self.log.get("1.0", "end-1c")

    def copy(self):
        self.root.clipboard_clear()
        self.root.clipboard_append(self.log_text())
        self.copy_btn.configure(text=self.t["copied"])
        self.root.after(1500, lambda: self.copy_btn.configure(text=self.t["btn_copy"]))

    def open_issue(self):
        import webbrowser
        webbrowser.open(f"https://github.com/{REPO}/issues/new/choose")

    # ------------------------------------------------------------------ worker -> screen

    def _log(self, s):
        self.log.configure(state="normal")
        self.log.insert("end", s)
        self.log.see("end")
        self.log.configure(state="disabled")

    def _poll(self):
        import queue
        try:
            while True:
                item = self.q.get_nowait()
                try:
                    if item[0] == "log":
                        self._log(item[1])
                    elif item[0] == "confirm":
                        self._ask(*item[1:])
                    else:
                        self._event(item[1], item[2])
                except Exception:                             # one bad event must not stop the window
                    import traceback
                    self._log(traceback.format_exc())
        except queue.Empty:
            pass
        finally:
            try:
                self.poll_id = self.root.after(50, self._poll)
            except self.tk.TclError:
                pass

    def _event(self, ev, info):
        if ev == "state":
            self.show(info["state"])
        elif ev == "progress":
            self.bar.configure(mode="determinate", value=100 * info["done"] / max(info["total"], 1))
        elif ev == "result":
            self.facts = info.get("facts") or {}
            if self.facts.get("backup"):
                self.session.setdefault("backup", self.facts["backup"])
            self.outcome = info["outcome"]
            if info.get("text"):
                self._log("\n" + info["text"].rstrip() + "\n")
            if self.outcome == "cancelled":
                self.show("stuck", self.t["cancelled_p"])
            else:
                self.show(self.outcome)


def gui_mode():
    w = Window(Flow, detect_lang())
    if len(sys.argv) > 1 and getattr(sys, "frozen", False):
        say("itefix.exe opens the repair window. For command line use (status, dump, info and others), use "
            f"itefix-cli.exe from https://github.com/{REPO}/releases")
    w.start()
    w.root.mainloop()
    return 0


def _gui_or_message():
    """the windowed exe has no console: if even the window can't start, say it in a message box"""
    try:
        return gui_mode()
    except Exception:
        import traceback
        if sys.platform == "win32":
            import ctypes
            ctypes.windll.user32.MessageBoxW(None, "itefix could not open its window. Please report the problem "
                                             f"at https://github.com/{REPO}/issues and include this text:\n\n"
                                             + traceback.format_exc(),
                                             "itefix", 0x10)
        return 1


def pe_subsystem(path):
    """2 for a windowed exe, 3 for a console one, None for anything that isn't a Windows exe"""
    try:
        with open(path, "rb") as f:
            head = f.read(4096)
        if head[:2] != b"MZ":
            return None
        pe = struct.unpack_from("<I", head, 0x3C)[0]
        if head[pe:pe + 4] != b"PE\0\0":
            return None
        return struct.unpack_from("<H", head, pe + 0x5C)[0]
    except (OSError, struct.error):
        return None


def windowed_exe():
    """the windowed itefix.exe, by how the exe itself was built. (a console check isn't enough: on CI and
    over ssh itefix-cli.exe runs with a console that has no window)"""
    return getattr(sys, "frozen", False) and pe_subsystem(sys.executable) == 2


def cmd_gui(a):
    try:
        import tkinter  # noqa: F401
    except ImportError:
        die("the window needs tkinter (on Linux the python3-tk package). all the commands work without it.")
    return gui_mode()


def cmd_fix(a):
    if sys.platform.startswith("linux") and os.geteuid() != 0:
        die("run it with sudo:  sudo itefix fix")
    devs = find_devices()
    if not isp_path():
        if any(d[0] == ASUS_VID for d in devs):
            say("your keyboard controller works normally right now (0B05 N-KEY). nothing to fix.")
            say("if the keyboard still doesn't type, it's something else (keys, cable, settings).")
            return 0
        die("keyboard controller not found at all. this tool only helps when it shows up as 048D:89DB "
            "\"ITE Upgrade Mode\".", 1)
    return run_fix(Chip(), a.yes)


UDEV ='ACTION=="add", SUBSYSTEM=="hidraw", ATTRS{idVendor}=="048d", ATTRS{idProduct}=="89db", ' \
       'TAG+="systemd", ENV{SYSTEMD_WANTS}+="itefix-auto.service"\n'
UNIT = """[Unit]
Description=itefix: repair the ASUS keyboard controller stuck in ITE Upgrade Mode

[Service]
Type=oneshot
ExecStart={exe} auto --ref {ref}
TimeoutStartSec=15min
"""


def cmd_install_auto(a):
    if not sys.platform.startswith("linux"):
        die("install-auto is Linux only for now. On Windows run 'itefix refresh' by hand.")
    if os.geteuid() != 0:
        die("run as root")
    ref, d = _ref_and_layout(a.ref)
    if not slot_ok(ref, d["slots"][0])[0]:
        die("app A in this reference has a bad checksum, it can't be used for auto repair")
    os.makedirs("/var/lib/itefix", exist_ok=True)
    dst = "/var/lib/itefix/reference.bin"
    with open(dst, "wb") as f:
        f.write(ref)
    os.chmod(dst, 0o444)
    exe = os.path.realpath(sys.argv[0])
    with open("/etc/systemd/system/itefix-auto.service", "w") as f:
        f.write(UNIT.format(exe=exe, ref=dst))
    with open("/etc/udev/rules.d/99-itefix.rules", "w") as f:
        f.write(UDEV)
    os.system("systemctl daemon-reload; udevadm control --reload")
    say(f"installed. When the controller shows up as 048D:89DB, {exe} refreshes app A from {dst}.")
    say("log: journalctl -u itefix-auto")
    return 0


# ----------------------------------------------------------------------------- self test (no hardware)

class SimChip:
    """In-memory model of the ISP block, to test the write logic without hardware."""

    def __init__(self, img):
        self.mem = bytearray(img)
        self.buf = bytearray(b"\xff" * SECTOR)
        self.reply = b""
        self.flen = 65
        self.erased, self.programmed = [], []

    def set_feature(self, p):
        op = p[0]
        if op == 0xD1:
            a, n = p[1] | p[2] << 8 | p[3] << 16, p[4]
            self.reply = bytes([0xD1, p[1], p[2], p[3], n]) + bytes(self.mem[a:a + n])
        elif op in (0xC1, 0xD0, 0xC0):
            off, n = p[1] | p[2] << 8, p[3]
            self.buf[off:off + n] = p[4:4 + n]
            s = sum(self.buf) & 0xFFFF
            self.reply = bytes([op, s & 0xFF, s >> 8])
        elif op == 0xC2:
            a = p[1] | p[2] << 8 | p[3] << 16
            self.mem[a:a + SECTOR] = b"\xff" * SECTOR
            self.erased.append(a)
        elif op == 0xC3:
            self.pending = p[1] | p[2] << 8 | p[3] << 16
        if op == 0xC0:
            a = self.pending
            self.mem[a:a + SECTOR] = bytes(x & y for x, y in zip(self.mem[a:a + SECTOR], self.buf))
            self.programmed.append(a)

    def get_feature(self):
        return self.reply + bytes(64)

    def close(self):
        pass


def cmd_selftest(a):
    import random
    time.sleep = lambda *_: None          # the simulated chip doesn't need the real hardware pauses
    rnd = random.Random(1)
    img = bytearray(rnd.getrandbits(8) for _ in range(CHIP_SIZE))
    img[0x3C000:0x40000] = b"\xff" * 0x4000
    for base, end in ((0x2000, 0x1D7FF), (0x20000, 0x3B7FF)):
        img[base:base + 2] = b"\0\0"
        s = (-sum(img[base + 2:end + 1])) & 0xFFFF
        img[base], img[base + 1] = s >> 8, s & 0xFF
    struct.pack_into("<6I", img, 0x3C030, 0x2002, 0x1D7FF, 0x2000, 0x20002, 0x3B7FF, 0x20000)
    img[0x3C048] = 0
    struct.pack_into("<H", img, 0x3C04A, 0x8252)
    ref = bytes(img)
    d = find_descriptor(ref)
    assert d and d["offset"] == 0x3C030 and all(slot_ok(ref, s)[0] for s in d["slots"])

    chip_img = bytearray(ref)
    for addr in (0x2C4E, 0x11418):          # two charge leaks, like on my laptop
        chip_img[addr] |= 0x20 if chip_img[addr] & 0x20 == 0 else 0x40
    sim = SimChip(chip_img)
    chip = Chip(transport=sim, writable=set(slot_sectors(d["slots"][0])))
    old = say
    globals()["say"] = lambda *x: None
    try:
        sectors = _plan(chip, ref, d, "A", allow_changes=False)
        rc = _write(chip, ref, sectors)
    finally:
        globals()["say"] = old
    assert rc == 0 and bytes(sim.mem[0x2000:0x1D800]) == ref[0x2000:0x1D800]
    assert not [x for x in sim.erased + sim.programmed if x < 0x2000 or ISP_BLOCK[0] <= x < ISP_BLOCK[1]]
    try:
        chip._guard(0x1000)
        raise AssertionError("guard did not stop a bootloader write")
    except SystemExit:
        pass
    sim2 = SimChip(chip_img)
    sim2.mem[0x5000] ^= 0xFF             # not a leak: must refuse
    chip2 = Chip(transport=sim2, writable=set(slot_sectors(d["slots"][0])))
    globals()["say"] = lambda *x: None
    err, sys.stderr = sys.stderr, open(os.devnull, "w")
    try:
        _plan(chip2, ref, d, "A", allow_changes=False)
        raise AssertionError("non-leak difference was not refused")
    except SystemExit:
        pass
    finally:
        globals()["say"] = old
        sys.stderr = err
    # 'fix' path 1: own app A still fine -> refreshed from the chip's own read
    import json
    globals()["say"] = lambda *x: None
    try:
        sim3 = SimChip(ref)
        assert run_fix(Chip(transport=sim3), yes=True, backup=False) == 0
        assert bytes(sim3.mem[0x2000:0x1D800]) == ref[0x2000:0x1D800]
        # 'fix' path 2: own app A broken -> clean dump of the same model from the repo index
        broken = bytearray(ref)
        broken[0x2010:0x2024] = b"FGA00000.TEST  .415\0"
        ref2 = bytes(broken)
        broken[0x9000] |= 0x01 if not broken[0x9000] & 1 else 0x02
        s2 = (-sum(ref2[0x2002:0x1D800])) & 0xFFFF
        fixed = bytearray(ref2)
        fixed[0x2000], fixed[0x2001] = s2 >> 8, s2 & 0xFF
        ref2 = bytes(fixed)
        broken[0x2000:0x2002] = ref2[0x2000:0x2002]
        sim4 = SimChip(broken)
        other_boot = bytearray(ref2)
        other_boot[0x900] ^= 0x5A             # newer version with a different bootloader build
        other_boot = bytes(other_boot)
        boot_hash = hashlib.sha256(bytes(broken[:0x2000])).hexdigest()
        idx = json.dumps([
            {"model": "TEST", "version": "999", "file": "TEST/new.bin", "boot_sha256": boot_hash,
             "sha256": hashlib.sha256(other_boot).hexdigest()},
            {"model": "TEST", "version": "415", "file": "TEST/x.bin", "boot_sha256": boot_hash,
             "sha256": hashlib.sha256(ref2).hexdigest()}]).encode()
        files = {"TEST/new.bin": other_boot, "TEST/x.bin": ref2}
        get = lambda url: idx if url.endswith("index.json") else files[url.split("firmware/")[1]]
        said = []
        globals()["say"] = lambda *x: said.append(" ".join(map(str, x)))
        assert run_fix(Chip(transport=sim4), yes=True, get=get, backup=False) == 0
        globals()["say"] = lambda *x: None
        assert not [x for x in said if "share your backup" in x]   # the repo already had it, don't ask for it
        assert bytes(sim4.mem[0x2000:0x1D800]) == ref2[0x2000:0x1D800]
        assert bytes(sim4.mem[:0x2000]) == bytes(broken[:0x2000])

        # 'fix' path 3: Zephyrus 2021-22 layout, table at 0x3FC00, app B blank. the repo has official
        # images without an ISP block, .009 and a newer .409 with the same bootloader: must stay on .0xx
        def zeph(version, seed):
            z = bytearray(ref)
            z[0x3C000:0x40000] = b"\xff" * 0x4000
            z[0x20000:0x3C000] = b"\xff" * 0x1C000
            r = random.Random(seed)
            z[0x3000:0x1D000] = bytes(r.getrandbits(8) for _ in range(0x1A000))
            z[0x1E100:0x1E10B] = b"ITE8297-BBK"
            name = f"FGA01200.TESTQ.{version}".encode() + b"\0"
            z[0x2010:0x2010 + len(name)] = name
            z[0x3C000:0x3C000 + len(name)] = name
            struct.pack_into("<6I", z, 0x3FC00, 0x2002, 0x1DFFF, 0x2000, 0x20002, 0x3BFFF, 0x20000)
            z[0x3FC18] = 0
            struct.pack_into("<H", z, 0x3FC1A, 0x19B6)
            z[0x2000:0x2002] = b"\0\0"
            s = (-sum(z[0x2002:0x1E000])) & 0xFFFF
            z[0x2000], z[0x2001] = s >> 8, s & 0xFF
            return z
        chip_z = zeph("009", 7)
        d_z = find_descriptor(bytes(chip_z))
        assert d_z and d_z["offset"] == 0x3FC00 and slot_ok(bytes(chip_z), d_z["slots"][0])[0]
        o009, o409 = bytes(zeph("009", 8)), zeph("409", 9)
        o009 = o009[:ISP_BLOCK[0]] + b"\xff" * 0x2000 + o009[ISP_BLOCK[1]:]
        o409[ISP_BLOCK[0]:ISP_BLOCK[1]] = b"\xff" * 0x2000
        o409 = bytes(o409)
        chip_z[0x7000] |= 0x10 if not chip_z[0x7000] & 0x10 else 0x20     # app A now broken
        zboot = hashlib.sha256(bytes(chip_z[:0x2000])).hexdigest()
        zidx = json.dumps([
            {"model": "TESTQ", "version": "409", "file": "TESTQ/409.bin", "boot_sha256": zboot,
             "sha256": hashlib.sha256(o409).hexdigest()},
            {"model": "TESTQ", "version": "009", "file": "TESTQ/009.bin", "boot_sha256": zboot,
             "sha256": hashlib.sha256(o009).hexdigest()}]).encode()
        zfiles = {"TESTQ/409.bin": o409, "TESTQ/009.bin": o009}
        zget = lambda url: zidx if url.endswith("index.json") else zfiles[url.split("firmware/")[1]]
        two = bytearray(chip_z)
        two[0x3C00F] = ord("4")                       # name record .009 -> .409, like a leaked bit
        assert repo_dump_for(bytes(two), "TESTQ", zget) == (None, None)
        sim5 = SimChip(chip_z)
        assert run_fix(Chip(transport=sim5), yes=True, get=zget, backup=False) == 0
        assert bytes(sim5.mem[0x2000:0x1E000]) == o009[0x2000:0x1E000]
        assert bytes(sim5.mem[:0x2000]) == bytes(chip_z[:0x2000])
        assert bytes(sim5.mem[ISP_BLOCK[0]:ISP_BLOCK[1]]) == bytes(chip_z[ISP_BLOCK[0]:ISP_BLOCK[1]])
        # same image, but the chip has no ISP block left: no way back, must refuse
        no_isp = bytearray(chip_z)
        no_isp[ISP_BLOCK[0]:ISP_BLOCK[1]] = b"\xff" * 0x2000
        err, sys.stderr = sys.stderr, open(os.devnull, "w")
        try:
            _plan(Chip(transport=SimChip(no_isp)), o009, d_z, "A", allow_changes=True)
            raise AssertionError("flash without an ISP block on the chip was not refused")
        except SystemExit:
            pass
        finally:
            sys.stderr = err

        # 'fix' path 4: the chip starts app B (GA402XZ, GU603VV), B has a leak, A is broken for good.
        # the repo has a dump of the same model with A bad and B good: B gets written, A is left alone
        b_lib = bytearray(ref)
        b_lib[0x2010:0x2024] = b"FGA00000.TESTB .415\0"
        b_lib[0x20010:0x20024] = b"FGA00000.TESTB .415\0"
        b_lib[0x3C048] = 1                                  # starts B first
        for base, end in ((0x2000, 0x1D7FF), (0x20000, 0x3B7FF)):
            b_lib[base:base + 2] = b"\0\0"
            s = (-sum(b_lib[base + 2:end + 1])) & 0xFFFF
            b_lib[base], b_lib[base + 1] = s >> 8, s & 0xFF
        b_lib[0x6000:0x6010] = bytes(16)                    # app A broken in the library file too
        b_lib = bytes(b_lib)
        d_b = find_descriptor(b_lib)
        assert d_b["select"] == 1 and not slot_ok(b_lib, d_b["slots"][0])[0] and slot_ok(b_lib, d_b["slots"][1])[0]
        chip_b = bytearray(b_lib)
        chip_b[0x30000] |= 0x20 if not chip_b[0x30000] & 0x20 else 0x40      # leak in B
        bidx = json.dumps([{"model": "TESTB", "version": "415", "file": "TESTB/b.bin", "app_a": "BAD", "app_b": "OK",
                            "boot_sha256": hashlib.sha256(b_lib[:0x2000]).hexdigest(),
                            "sha256": hashlib.sha256(b_lib).hexdigest()}]).encode()
        bget = lambda url: bidx if url.endswith("index.json") else b_lib
        sim6 = SimChip(chip_b)
        assert run_fix(Chip(transport=sim6), yes=True, get=bget, backup=False) == 0
        assert bytes(sim6.mem[0x20000:0x3B800]) == b_lib[0x20000:0x3B800]
        assert bytes(sim6.mem[0x2000:0x1E000]) == bytes(chip_b[0x2000:0x1E000])      # A not touched
        assert not [x for x in sim6.erased if x < 0x20000]
        # same chip, but the library only has a file with both copies bad: must not write anything
        bidx2 = json.dumps([{"model": "TESTB", "version": "415", "file": "TESTB/b.bin", "app_a": "BAD", "app_b": "BAD",
                             "boot_sha256": hashlib.sha256(b_lib[:0x2000]).hexdigest(),
                             "sha256": hashlib.sha256(b_lib).hexdigest()}]).encode()
        sim7 = SimChip(chip_b)
        err, sys.stderr = sys.stderr, open(os.devnull, "w")
        try:
            run_fix(Chip(transport=sim7), yes=True, get=lambda url: bidx2 if url.endswith("index.json") else b_lib,
                    backup=False)
            raise AssertionError("fix wrote something without a clean copy of the slot the chip starts")
        except SystemExit:
            assert not sim7.erased and not sim7.programmed
        finally:
            sys.stderr = err

        # 'fix' path 5: ProArt P16 layout (#3). table at 0x31830 after app B, a copy of it inside the app code.
        # A half written (32 bytes, then FF), B fine and selected: A has to be written from the repo, B left alone
        p = bytearray(rnd.getrandbits(8) for _ in range(CHIP_SIZE))
        p[0x13800:0x1E000] = b"\xff" * 0xA800
        p[0x31800:0x40000] = b"\xff" * 0xE800
        p_tbl = struct.pack("<6I", 0x2002, 0x137FF, 0x2000, 0x20002, 0x317FF, 0x20000)
        p[0x30000:0x30018] = p_tbl                          # decoy inside app B
        p[0x31800:0x31814] = b"FGA00000.TESTP.004\0\0"
        p[0x31830:0x31848] = p_tbl
        p[0x31848] = 1
        struct.pack_into("<H", p, 0x3184A, 0x8252)
        for base, end in ((0x2000, 0x137FF), (0x20000, 0x317FF)):
            p[base + 0x10:base + 0x24] = b"FGA00000.TESTP.005\0\0"
            p[base:base + 2] = b"\0\0"
            s = (-sum(p[base + 2:end + 1])) & 0xFFFF
            p[base], p[base + 1] = s >> 8, s & 0xFF
        p = bytes(p)
        d_p = find_descriptor(p)
        assert d_p and d_p["offset"] == 0x31830 and d_p["select"] == 1 and all(slot_ok(p, x)[0] for x in d_p["slots"])
        chip_p = bytearray(p)
        chip_p[0x2020:0x2400] = b"\xff" * 0x3E0
        assert chip_firmware(bytes(chip_p)) == ("TESTP", "005")
        pidx = json.dumps([{"model": "TESTP", "version": "005", "file": "TESTP/p.bin", "app_a": "OK", "app_b": "OK",
                            "boot_sha256": hashlib.sha256(p[:0x2000]).hexdigest(),
                            "sha256": hashlib.sha256(p).hexdigest()}]).encode()
        sim8 = SimChip(chip_p)
        assert run_fix(Chip(transport=sim8), yes=True, get=lambda url: pidx if url.endswith("index.json") else p,
                       backup=False) == 0
        assert bytes(sim8.mem) == p                                         # A whole again, nothing else changed
        assert sim8.erased and not [x for x in sim8.erased if x >= 0x13800]  # B not touched
        # nothing for TESTP in the repo: only B gets refreshed, A is left as it is (and fix says it may not help)
        sim9 = SimChip(chip_p)
        said = []
        globals()["say"] = lambda *x: said.append(" ".join(map(str, x)))
        assert run_fix(Chip(transport=sim9), yes=True, get=lambda url: b"[]" if url.endswith("index.json") else p,
                       backup=False) == 0
        globals()["say"] = lambda *x: None
        assert [x for x in said if "share your backup" in x]        # not in the repo yet: ask for the dump
        assert bytes(sim9.mem) == bytes(chip_p) and not [x for x in sim9.erased if x < 0x20000]

        # double click on itefix.exe: talks plainly, never closes the window on its own, writes only after YES
        def script(*answers):
            asked = []
            def inp(prompt=""):
                asked.append(prompt)
                return answers[len(asked) - 1] if len(asked) <= len(answers) else ""
            return inp, asked
        nkey = [(ASUS_VID, 0x19B6, "p", "N-KEY Device")]
        stuck = [(ITE_VID, ITE_PID, "p", "ITE Upgrade Mode")]
        err, sys.stderr = sys.stderr, open(os.devnull, "w")
        try:
            sim_a = SimChip(ref)                                    # (a) controller fine: nothing to do
            inp, asked = script()
            assert double_click_mode(devices=nkey, chip=Chip(transport=sim_a), get=get, inp=inp, backup=False) == 0
            assert not sim_a.erased and "close" in asked[-1]
            sim_b = SimChip(broken)                                 # (b) stuck, user types YES: repaired
            inp, asked = script("YES")
            said = []
            globals()["say"] = lambda *x: said.append(" ".join(map(str, x)))
            assert double_click_mode(devices=stuck, chip=Chip(transport=sim_b), get=get, inp=inp, backup=False) == 0
            globals()["say"] = lambda *x: None
            assert any("Shift" in line for line in said)            # Fast Startup keeps the chip from resetting (#11)
            assert bytes(sim_b.mem[0x2000:0x1D800]) == ref2[0x2000:0x1D800] and "close" in asked[-1]
            inp, asked = script()                                   # (c) no keyboard controller at all
            assert double_click_mode(devices=[], chip=None, get=get, inp=inp, backup=False) != 0
            assert "close" in asked[-1]
            sim_d = SimChip(broken)                                 # (d) stuck, user types something else
            inp, asked = script("no")
            assert double_click_mode(devices=stuck, chip=Chip(transport=sim_d), get=get, inp=inp, backup=False) != 0
            assert not sim_d.erased and not sim_d.programmed and "close" in asked[-1]
            def eof(prompt=""):                                     # (e) no console input at all (stdin closed)
                raise EOFError
            assert double_click_mode(devices=[], chip=None, get=get, inp=eof, backup=False) != 0
            said = []
            globals()["say"] = lambda *x: said.append(" ".join(map(str, x)))
            inp, asked = script()                                   # (f) 89DB without feature reports: not the fixable case
            assert double_click_mode(devices=[(ITE_VID, ITE_PID, "p", "ITE Upgrade Mode (no feature reports)")],
                                     chip=object(), get=get, inp=inp, backup=False) != 0
            assert not any("exactly what" in x for x in said) and "close" in asked[-1]
            class Boom:
                def read_range(self, *a):
                    raise KeyError("app_a")
            class Refuse:
                def read_range(self, *a):
                    raise SystemExit("refusing to touch sector 0x1000")
            said.clear()                                            # (g) a crash: the whole error stays on screen
            assert double_click_mode(devices=stuck, chip=Boom(), get=get, inp=script()[0], backup=False) != 0
            assert any("KeyError" in x for x in said)
            said.clear()                                            # (h) a refusal with a text: the text is shown
            assert double_click_mode(devices=stuck, chip=Refuse(), get=get, inp=script()[0], backup=False) != 0
            assert any("refusing to touch" in x for x in said)
            globals()["say"] = lambda *x: None

            # the window's flow: the same fix, a Write click instead of YES, progress and facts for the screen
            events = []
            on = lambda ev, **info: events.append((ev, info))
            sim_f = SimChip(broken)
            fl = Flow(devices=stuck, chip=Chip(transport=sim_f), get=get, backup=False, on=on, confirm=lambda f: True)
            assert fl.check() == "stuck" and fl.fix() == "done"
            prog = [i for e, i in events if e == "progress"]
            assert prog and prog[-1]["done"] == prog[-1]["total"] > 0
            assert fl.facts["jobs"] == [("A", "repo")] and fl.facts["model"] == "TEST"
            assert fl.facts["source_model"] == "TEST"                # the Write dialog names the file's model
            assert ("state", {"state": "writing"}) in events
            assert bytes(sim_f.mem[0x2000:0x1D800]) == ref2[0x2000:0x1D800]
            sim_c = SimChip(broken)                                 # Cancel: nothing written
            fl = Flow(devices=stuck, chip=Chip(transport=sim_c), get=get, backup=False, on=on, confirm=lambda f: False)
            assert fl.fix() == "cancelled" and not sim_c.erased and not sim_c.programmed
            for bad, words in ((Boom(), "KeyError"), (Refuse(), "refusing to touch")):   # crashes keep their text
                events.clear()
                assert Flow(devices=stuck, chip=bad, get=get, backup=False, on=on, confirm=lambda f: True).fix() == "error"
                assert any(e == "result" and words in i["text"] for e, i in events)
            both = bytearray(broken)                                # A and B broken, nothing in the repo
            both[0x21000] ^= 0x10
            sim_n = SimChip(both)
            fl = Flow(devices=stuck, chip=Chip(transport=sim_n), get=lambda url: b"[]", backup=False, on=on,
                      confirm=lambda f: True)
            assert fl.fix() == "no-clean" and not sim_n.erased
            def offline(url):                                       # no internet: its own screen, not "no clean firmware"
                raise OSError("no network")
            fl = Flow(devices=stuck, chip=Chip(transport=SimChip(both)), get=offline, backup=False, on=on,
                      confirm=lambda f: True)
            assert fl.fix() == "offline"
            said.clear()                                            # Details says what the check found
            globals()["say"] = lambda *x: said.append(" ".join(map(str, x)))
            Flow(devices=[(ITE_VID, ITE_PID, "p", "x (no feature reports)")]).check()
            globals()["say"] = lambda *x: None
            assert any("048d:89db" in x for x in said) and any("cannot access" in x for x in said)
            import tempfile                                         # two backups in the same second: two files
            home, real_home, real_strftime = tempfile.mkdtemp(), user_home, time.strftime
            globals()["user_home"], time.strftime = (lambda: home), (lambda f, *a: "itefix-backup-same")
            try:
                b1, b2 = save_backup(b"first"), save_backup(b"second")
                assert b1 != b2 and open(b1, "rb").read() == b"first" and open(b2, "rb").read() == b"second"
            finally:
                globals()["user_home"], time.strftime = real_home, real_strftime
                import shutil
                shutil.rmtree(home, ignore_errors=True)
            for devs, st in ((stuck, "stuck"), (nkey, "normal"), ([], "none"),
                             ([(ITE_VID, ITE_PID, "p", "x (no feature reports)")], "unreachable")):
                assert Flow(devices=devs).check() == st
            for lang, texts in UI.items():                         # every language has every text
                assert set(texts) == set(UI["en"]), lang
                for k, v in texts.items():
                    assert sorted(re.findall(r"\{\w+\}", v)) == sorted(re.findall(r"\{\w+\}", UI["en"][k])), (lang, k)
                    assert "\u2014" not in v, (lang, k)
            env = os.environ.get("ITEFIX_LANG")
            try:
                os.environ["ITEFIX_LANG"] = "xx"
                assert detect_lang() == "en"
                os.environ["ITEFIX_LANG"] = "ru_RU"
                assert detect_lang() == "ru"
            finally:
                os.environ.pop("ITEFIX_LANG", None) if env is None else os.environ.__setitem__("ITEFIX_LANG", env)

            # the window itself, where tkinter and a screen exist (the windowed exe, the CI python)
            try:
                import tkinter
                tkinter.Tk().destroy()
            except Exception:
                tkinter = None
            # which exe is this: the windowed one (PE subsystem 2) opens the window, the console one (3) never does
            import tempfile
            with tempfile.TemporaryDirectory() as tmp:
                for sub in (2, 3):
                    pe = bytearray(512)
                    pe[:2], pe[0x3C:0x40], pe[0x80:0x84] = b"MZ", struct.pack("<I", 0x80), b"PE\0\0"
                    struct.pack_into("<H", pe, 0x80 + 0x5C, sub)
                    open(os.path.join(tmp, "x.exe"), "wb").write(pe)
                    assert pe_subsystem(os.path.join(tmp, "x.exe")) == sub
                open(os.path.join(tmp, "x.exe"), "wb").write(b"#!/bin/sh\n")
                assert pe_subsystem(os.path.join(tmp, "x.exe")) is None
            window = "window skipped (no tkinter)"
            if tkinter:
                window = "window"
                import gc
                gc.disable()        # many windows here: old ones must be freed in this thread, never in a worker
                def pump(w, until, limit=20):
                    end = time.monotonic() + limit
                    while not until() and time.monotonic() < end:
                        w.root.update()
                    return until()
                sim_w = SimChip(broken)                             # stuck, Fix, Write: done, in russian
                w = Window(lambda: Flow(devices=stuck, chip=Chip(transport=sim_w), get=get, backup=False), "ru",
                           confirm=lambda facts: True, capture=False)
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck") and w.primary["text"] == UI["ru"]["btn_fix"]
                w.primary.invoke()
                assert pump(w, lambda: w.state == "done"), w.state
                assert w.heading.get() == UI["ru"]["done_h"]
                assert bytes(sim_w.mem[0x2000:0x1D800]) == ref2[0x2000:0x1D800]
                warned = []
                w.warn = warned.append
                w.state = "writing"                                 # refuses to close while it writes
                w.on_close()
                assert warned and w.root.winfo_exists()
                w.state = "done"
                w.on_close()
                sim_x = SimChip(broken)                             # Cancel: back to stuck, nothing written
                w = Window(lambda: Flow(devices=stuck, chip=Chip(transport=sim_x), get=get, backup=False), "en",
                           confirm=lambda facts: False, capture=False)
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck")
                w.primary.invoke()
                assert pump(w, lambda: w.outcome == "cancelled") and w.state == "stuck"
                assert w.body.get() == UI["en"]["cancelled_p"] and not sim_x.erased
                w.close()
                gc.collect()
                w = Window(lambda: Flow(devices=stuck, chip=Boom(), get=get, backup=False), "en",
                           confirm=lambda facts: True, capture=False)    # a crash: error screen, details open
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck")
                w.primary.invoke()
                assert pump(w, lambda: w.state == "error") and w.details_open and "KeyError" in w.log_text()
                w.close()
                gc.collect()
                w = Window(lambda: Flow(devices=[]), "zh", capture=False)    # nothing found: says so, can retry
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "none") and w.heading.get() == UI["zh"]["none_h"]
                w.close()
                gc.collect()
                sim_y = SimChip(broken)                             # the real Write dialog, closed with X: Cancel
                w = Window(lambda: Flow(devices=stuck, chip=Chip(transport=sim_y), get=get, backup=False), "en",
                           capture=False)
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck")
                w.primary.invoke()
                assert pump(w, lambda: w.dialog is not None and w.dialog.winfo_exists())
                w.on_close()                                        # main window X while the dialog is open
                assert not sim_y.erased and not sim_y.programmed
                made = []                                           # a double click on Fix starts one fix, not two
                def factory():
                    made.append(1)
                    return Flow(devices=stuck, chip=Chip(transport=SimChip(broken)), get=get, backup=False)
                w = Window(factory, "en", confirm=lambda facts: True, capture=False)
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck")
                n = len(made)
                w.primary.invoke()
                w.primary.invoke()
                assert len(made) == n + 1 and pump(w, lambda: w.state == "done")
                w.close()
                gc.collect()
                sim_z = SimChip(broken)                             # Write click: "writing" at once, no gap to close in
                w = Window(lambda: Flow(devices=stuck, chip=Chip(transport=sim_z), get=get, backup=False), "en",
                           capture=False)
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "stuck")
                w.primary.invoke()
                assert pump(w, lambda: w.dialog is not None and w.dialog.winfo_exists())
                w.write_btn.invoke()
                warned = []
                w.warn = warned.append
                assert w.state == "writing"
                w.on_close()
                assert warned and w.root.winfo_exists() and pump(w, lambda: w.state == "done")
                w.close()
                gc.collect()
                w = Window(lambda: Flow(devices=[]), "en", capture=False)    # a broken event doesn't stop the window
                w.root.withdraw()
                w.start()
                assert pump(w, lambda: w.state == "none")
                w.q.put(("ev", "state", {"state": "nope"}))
                w.q.put(("ev", "state", {"state": "normal"}))
                assert pump(w, lambda: w.state == "normal")
                w.close()
                gc.collect()
                class Flaky(SimChip):                               # the device drops while one sector is programmed
                    def __init__(self, img, bad):
                        super().__init__(img)
                        self.bad, self.on = bad, True
                    def set_feature(self, p):
                        if not (self.on and p[0] == 0xC0 and self.pending == self.bad):
                            super().set_feature(p)
                own = bytearray(ref)                                # A fine, B broken, nothing in the repo
                own[0x21000] ^= 0x10
                flaky = Flaky(bytes(own), 0x8000)
                import tempfile
                home, real_home = tempfile.mkdtemp(), user_home
                globals()["user_home"] = lambda: home
                try:
                    w = Window(lambda: Flow(devices=stuck, chip=Chip(transport=flaky), get=lambda url: b"[]"), "en",
                               confirm=lambda facts: True, capture=False)
                    w.root.withdraw()
                    w.start()
                    assert pump(w, lambda: w.state == "stuck")
                    w.primary.invoke()
                    assert pump(w, lambda: w.state == "failed")
                    first = w.session["backup"]
                    assert first in w.body.get()
                    flaky.on = False
                    w.primary.invoke()                              # Try again: A is half written now
                    assert pump(w, lambda: w.state == "no-clean")
                    assert first in w.body.get()                    # still the backup from before the write
                    assert slot_state(open(first, "rb").read(), d["slots"][0]) == "ok"
                    w.close()
                    gc.collect()
                finally:
                    globals()["user_home"] = real_home
                    import shutil
                    shutil.rmtree(home, ignore_errors=True)
                    gc.collect()
                    gc.enable()
        finally:
            sys.stderr = err
    finally:
        globals()["say"] = old
    say("selftest OK: leaks repaired, bootloader and ISP block never touched, foreign data refused, fix works both ways, 0x3FC00 layout and ISP-less images, stays on the chip branch, repairs every broken copy it has a clean source for, ProArt P16 layout, double-click mode, " + window)
    return 0


# ----------------------------------------------------------------------------- main

def main():
    if windowed_exe():                                            # the windowed itefix.exe: always the window
        return _gui_or_message()
    if getattr(sys, "frozen", False) and len(sys.argv) == 1:      # itefix-cli.exe opened with a double click
        return double_click_mode()
    p = argparse.ArgumentParser(prog="itefix", description="ASUS ROG keyboard stuck in ITE Upgrade Mode (048D:89DB): dump, check, repair.")
    p.add_argument("--version", action="version", version=VERSION)
    sub = p.add_subparsers(dest="cmd")
    sub.add_parser("status", help="what the keyboard controller shows up as right now")
    s = sub.add_parser("fix", help="the easy way: backup, pick the right firmware, repair (asks before writing)")
    s.add_argument("-y", "--yes", action="store_true")
    s = sub.add_parser("dump", help="read the whole 256 KiB flash (read only, safe)")
    s.add_argument("-o", "--output")
    s.add_argument("--passes", type=int, default=2)
    s = sub.add_parser("info", help="show what is inside a dump or an ASUS FGA image (offline)")
    s.add_argument("file")
    s = sub.add_parser("check", help="compare the chip with a reference dump (read only)")
    s.add_argument("--ref", required=True)
    for name, hlp in (("refresh", "rewrite app sectors from your own good dump (fixes leaked bits)"),
                      ("flash", "write app sectors from an official ASUS image of the SAME model")):
        s = sub.add_parser(name, help=hlp)
        if name == "refresh":
            s.add_argument("--ref", required=True)
        else:
            s.add_argument("image")
        s.add_argument("--slots", default="A", choices=["A", "B", "AB", "a", "b", "ab"])
        s.add_argument("-y", "--yes", action="store_true")
    s = sub.add_parser("auto", help="non interactive refresh, for udev/systemd")
    s.add_argument("--ref", required=True)
    s = sub.add_parser("install-auto", help="Linux: repair automatically whenever 048D:89DB shows up")
    s.add_argument("--ref", required=True)
    sub.add_parser("selftest", help="test the write logic on a simulated chip (no hardware)")
    sub.add_parser("gui", help="the window, same as double clicking itefix.exe")
    a = p.parse_args()
    cmds = {"status": cmd_status, "fix": cmd_fix, "dump": cmd_dump, "info": cmd_info, "check": cmd_check,
            "refresh": cmd_refresh, "flash": cmd_flash, "auto": cmd_auto,
            "install-auto": cmd_install_auto, "selftest": cmd_selftest, "gui": cmd_gui}
    if not a.cmd:
        p.print_help()
        return 0
    return cmds[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        die("interrupted")
