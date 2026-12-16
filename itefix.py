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
import struct
import sys
import time

VERSION = "0.4.0"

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


def _write(chip, ref, sectors):
    say(f"== writing {len(sectors)} sectors")
    prot0 = chip.read_range(0, 0x2000) + chip.read_range(*ISP_BLOCK)
    t, failed = time.time(), []
    for i, s in enumerate(sectors, 1):
        if not chip.write_sector(s, ref[s:s + SECTOR]):
            failed.append(s)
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
    path = os.path.join(user_home(), time.strftime("itefix-backup-%Y%m%d-%H%M%S.bin"))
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


def run_fix(chip, yes, get=fetch, backup=True):
    say("== step 1: reading your keyboard chip (nothing is written yet)")
    img = chip.read_range(0, CHIP_SIZE)
    again = chip.read_range(0, CHIP_SIZE)
    if img != again:
        say("  two reads gave different data, some cells are really weak. using the first read.")
    if backup:
        say(f"  backup saved: {save_backup(img)}  (keep it, it's a copy of your chip)")
    d = describe(img, "your chip")
    if not d:
        die("this keyboard chip has a layout itefix doesn't know (for example ITE8259 on the 2025 Flow Z13). "
            "nothing was written. please open an issue with the text above.", 4)
    model, version = chip_firmware(img)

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
    if not jobs:
        good = [i for i in order if state[i] == "ok"]
        if not good:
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

    plans = []
    for i, ref in jobs:
        chip.writable = set(slot_sectors(d["slots"][i]))
        plans.append((i, ref, _plan(chip, ref, d, "AB"[i], allow_changes=ref is not img)))
    if not yes:
        total = sum(len(p[2]) for p in plans)
        say(f"\nabout to rewrite app {' and '.join('AB'[p[0]] for p in plans)} of the keyboard firmware "
            f"({total} small blocks, under a minute).")
        say("keep the laptop on the charger and don't close the lid.")
        if input("type YES and press Enter to continue: ").strip() != "YES":
            die("cancelled, nothing was written")
    say("== step 3: writing")
    for i, ref, sectors in plans:
        chip.writable = set(slot_sectors(d["slots"][i]))
        say(f"  app {'AB'[i]}")
        rc = _write(chip, ref, sectors)
        if rc:
            break
    if rc == 0:
        say("\nDONE. now either wait up to 10 minutes, or shut the laptop down completely and turn it on again.")
        say("if the keyboard works after that, it's fixed.")
        if model:
            say(f"if your model ({model}) is not in https://github.com/{REPO}/tree/main/firmware yet, please share "
                "your backup file there (open an issue, 'share a dump'). it helps the next person.")
    return rc


def load_image_bytes(data):
    if data[:len(FGA_HEADER)] == FGA_HEADER:
        data = data[0x100:]
    return data + b"\xff" * (CHIP_SIZE - len(data)), "dump"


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
        assert run_fix(Chip(transport=sim4), yes=True, get=get, backup=False) == 0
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
        assert run_fix(Chip(transport=sim9), yes=True, get=lambda url: b"[]" if url.endswith("index.json") else p,
                       backup=False) == 0
        assert bytes(sim9.mem) == bytes(chip_p) and not [x for x in sim9.erased if x < 0x20000]
    finally:
        globals()["say"] = old
    say("selftest OK: leaks repaired, bootloader and ISP block never touched, foreign data refused, fix works both ways, 0x3FC00 layout and ISP-less images, stays on the chip branch, repairs every broken copy it has a clean source for, ProArt P16 layout")
    return 0


# ----------------------------------------------------------------------------- main

def main():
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
    a = p.parse_args()
    cmds = {"status": cmd_status, "fix": cmd_fix, "dump": cmd_dump, "info": cmd_info, "check": cmd_check,
            "refresh": cmd_refresh, "flash": cmd_flash, "auto": cmd_auto,
            "install-auto": cmd_install_auto, "selftest": cmd_selftest}
    if not a.cmd:
        p.print_help()
        return 0
    return cmds[a.cmd](a)


if __name__ == "__main__":
    try:
        sys.exit(main())
    except KeyboardInterrupt:
        die("interrupted")
