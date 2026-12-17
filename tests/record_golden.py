#!/usr/bin/env python3
"""records what itefix.py 0.6.0 (the last Python version) does for every scenario in tests/scenarios.json
-> tests/golden.json: every HID report to and from the simulated chip (sha256 of the stream), all printed
text, the exit code, the final chip content. tests/golden.rs replays the same scenarios on the Rust code
and must get the same. Linux only (it forks).

    git show v0.6.0:itefix.py > /tmp/itefix-0.6.0.py
    python3 -I tests/record_golden.py /tmp/itefix-0.6.0.py scenarios   # write tests/scenarios.json
    python3 -I tests/record_golden.py /tmp/itefix-0.6.0.py golden      # run them, write tests/golden.json

the firmware list the runs see is tests/index-0.6.0.json, so a dump added to firmware/ later changes nothing.
"""
import builtins
import hashlib
import importlib.util
import io
import json
import multiprocessing
import os
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
os.chdir(ROOT)
spec = importlib.util.spec_from_file_location("itefix", os.path.abspath(sys.argv[1]))
T = importlib.util.module_from_spec(spec)
spec.loader.exec_module(T)

ITE = [0x048D, 0x89DB, "/dev/hidraw3", "ITE Upgrade Mode"]
ITE_NOFEAT = [0x048D, 0x89DB, "/dev/hidraw4", "ITE Upgrade Mode (no feature reports)"]
NKEY = [0x0B05, 0x19B6, "/dev/hidraw2", "N-KEY Device"]
DMI = "ASUS TEST LAPTOP"


# ----------------------------------------------------------------------------- scenarios

def rel(p):
    return os.path.relpath(p, ROOT).replace(os.sep, "/")


def all_files():
    out = []
    for dp, _, fs in os.walk(os.path.join(ROOT, "firmware")):
        for f in fs:
            if not f.endswith((".md", ".json")):
                out.append(rel(os.path.join(dp, f)))
    return sorted(out)


def leak(img, slot, k=0):
    """a 0 -> 1 flip somewhere in the middle of a slot, k picks another place"""
    start, end, base = slot
    a = base + 0x400 * (5 + 7 * k) + 0x37
    while a < end:
        if img[a] != 0xFF:
            for bit in range(8):
                if not img[a] & (1 << bit):
                    return ["or", a, 1 << bit]
        a += 1
    raise ValueError("no place for a leak")


def other(img, slot):
    start, end, base = slot
    a = base + 0x400 * 9 + 0x11
    while img[a] in (0x00, 0xFF):
        a += 1
    return ["xor", a, 0xFF]


def erase(slot):
    start, end, base = slot
    s = base + 0x400 * 12
    return ["fill", s, s + 0x400, 0xFF]


def unname(img):
    """turn every FGA model name on the chip into $..$ (like the 2021 Strix that store $8252$)"""
    eds = []
    for off, name in T.strings_at(img, b"FGA"):
        parts = name.split(".")
        if len(parts) == 3 and parts[1].strip().isalnum():
            a = off + len(parts[0]) + 1
            eds.append(["bytes", a, ("$" * len(parts[1].strip())).encode().hex()])
    return eds


def scenarios():
    files = all_files()
    imgs = {f: T.load_image(os.path.join(ROOT, f))[0] for f in files}
    descs = {f: T.find_descriptor(imgs[f]) for f in files}
    sc = []
    for f in files:
        sc.append({"name": f"info {f}", "kind": "info", "file": f})
    for f in files:
        img, d = imgs[f], descs[f]
        states = [T.slot_state(img, s) for s in d["slots"]]
        ok = [i for i in (0, 1) if states[i] == "ok"]
        sc.append({"name": f"fix clean {f}", "kind": "fix", "chip": {"file": f, "edits": []}, "repo": "real",
                   "yes": True, "model_name": DMI})
        i = ok[0]
        sc.append({"name": f"fix leak{'AB'[i]} {f}", "kind": "fix",
                   "chip": {"file": f, "edits": [leak(img, d["slots"][i])]}, "repo": "real", "yes": True,
                   "model_name": DMI})

    # one of each layout, plus every real dump: every way through the program
    by_layout, picks = {}, []
    for f in files:
        img, d = imgs[f], descs[f]
        key = (d["offset"], tuple(T.slot_state(img, s) for s in d["slots"]), T.isp_blank(img),
               img[:9] == b"$INVENTEC" or open(os.path.join(ROOT, f), "rb").read(9) == b"$INVENTEC")
        by_layout.setdefault(key, []).append(f)
    for key, fs in sorted(by_layout.items(), key=str):
        picks += fs[:2]
    for f in files:
        if not f.startswith("firmware/asus/") and f not in picks:
            picks.append(f)
    asus_same_layout = {}
    for f in files:
        asus_same_layout.setdefault(descs[f]["offset"], []).append(f)

    for f in picks:
        img, d = imgs[f], descs[f]
        states = [T.slot_state(img, s) for s in d["slots"]]
        ok = [i for i in (0, 1) if states[i] == "ok"]
        first = ok[0]
        lk = leak(img, d["slots"][first])
        chip = lambda eds: {"file": f, "edits": eds}
        base = {"repo": "real", "yes": True, "model_name": DMI}
        for i in ok:
            sc.append({"name": f"fix leak{'AB'[i]}-2 {f}", "kind": "fix",
                       "chip": chip([leak(img, d["slots"][i], 1)]), **base})
        if len(ok) == 2:
            sc.append({"name": f"fix leakAB {f}", "kind": "fix",
                       "chip": chip([leak(img, d["slots"][0]), leak(img, d["slots"][1], 2)]), **base})
            sc.append({"name": f"fix leak3 {f}", "kind": "fix",
                       "chip": chip([leak(img, d["slots"][1], k) for k in range(3)]), **base})
        sc.append({"name": f"fix other {f}", "kind": "fix", "chip": chip([other(img, d["slots"][first])]), **base})
        sc.append({"name": f"fix erased {f}", "kind": "fix", "chip": chip([erase(d["slots"][first])]), **base})
        sc.append({"name": f"fix offline {f}", "kind": "fix", "chip": chip([lk]), **{**base, "repo": "offline"}})
        sc.append({"name": f"fix empty-repo {f}", "kind": "fix", "chip": chip([lk]), **{**base, "repo": "empty"}})
        sc.append({"name": f"fix ask-no {f}", "kind": "fix", "chip": chip([lk]),
                   **{**base, "yes": False, "answers": ["no"]}})
        sc.append({"name": f"fix ask-yes {f}", "kind": "fix", "chip": chip([lk]),
                   **{**base, "yes": False, "answers": ["YES"]}})
        sc.append({"name": f"fix flaky {f}", "kind": "fix", "chip": chip([lk]),
                   **{**base, "flaky": lk[1] // 0x400 * 0x400}})
        sc.append({"name": f"fix progress {f}", "kind": "fix", "chip": chip([lk]), **{**base, "progress": True}})
        nm = unname(img)
        if nm:
            model = T.chip_firmware(img)[0]
            sc.append({"name": f"fix unnamed {f}", "kind": "fix", "chip": chip(nm),
                       **{**base, "model_name": f"ROG Strix {model}_{model}"}})
            sc.append({"name": f"fix unnamed-nodmi {f}", "kind": "fix", "chip": chip(nm), **base})
        others = [g for g in asus_same_layout[d["offset"]] if g != f]
        for name, kind, ref, slots, eds in (
                ("refresh", "refresh", f, "A" if states[0] == "ok" else "B", [lk]),
                ("refresh-AB", "refresh", f, "AB", [lk]),
                ("refresh-wrong", "refresh", others[0] if others else f, "A", [lk]),
                ("flash", "flash", others[-1] if others else f, "A", [lk]),
                ("check", "check", f, "A", [lk]),
                ("check-other", "check", others[0] if others else f, "A", [lk]),
                ("auto", "auto", f, "A", [lk])):
            sc.append({"name": f"{name} {f}", "kind": kind, "chip": chip(eds), "ref": ref, "slots": slots,
                       "yes": True, "devices": [ITE], "model_name": DMI})
        sc.append({"name": f"refresh-ask {f}", "kind": "refresh", "chip": chip([lk]), "ref": f, "slots": "A",
                   "yes": False, "answers": ["YES"], "devices": [ITE], "model_name": DMI})
        sc.append({"name": f"refresh-ask-no {f}", "kind": "refresh", "chip": chip([lk]), "ref": f, "slots": "A",
                   "yes": False, "answers": ["nope"], "devices": [ITE], "model_name": DMI})
        sc.append({"name": f"cmdfix {f}", "kind": "cmdfix", "chip": chip([lk]), "devices": [NKEY, ITE],
                   "root": True, "yes": True, "repo": "real", "model_name": DMI})
        sc.append({"name": f"dump {f}", "kind": "dump", "chip": chip([lk]), "devices": [ITE], "passes": 2,
                   "model_name": DMI})
        for nm2, ans in (("yes", ["YES"]), ("no", ["no"])):
            sc.append({"name": f"double-click {nm2} {f}", "kind": "double_click", "chip": chip([lk]),
                       "devices": [ITE], "answers": ans, "repo": "real", "model_name": DMI})
        for nm2, conf in (("write", True), ("cancel", False)):
            sc.append({"name": f"flow {nm2} {f}", "kind": "flow", "chip": chip([lk]), "devices": [ITE],
                       "confirm": conf, "repo": "real", "model_name": DMI})
        sc.append({"name": f"flow offline {f}", "kind": "flow", "chip": chip([lk]), "devices": [ITE],
                   "confirm": True, "repo": "offline", "model_name": DMI})

    f0 = picks[0]
    for nm2, devs, root in (("stuck", [ITE], True), ("normal", [NKEY], True), ("both", [NKEY, ITE], True),
                            ("none-root", [], True), ("none-user", [], False),
                            ("nofeat", [ITE_NOFEAT], True)):
        sc.append({"name": f"status {nm2}", "kind": "status", "devices": devs, "root": root, "model_name": DMI})
    for nm2, devs, root in (("normal", [NKEY], True), ("none", [], True), ("user", [ITE], False),
                            ("nofeat", [ITE_NOFEAT], True)):
        sc.append({"name": f"cmdfix {nm2}", "kind": "cmdfix", "chip": {"file": f0, "edits": []}, "devices": devs,
                   "root": root, "yes": True, "repo": "real", "model_name": DMI})
        sc.append({"name": f"auto {nm2}", "kind": "auto", "chip": {"file": f0, "edits": []}, "ref": f0,
                   "devices": devs, "model_name": DMI})
    for nm2, devs in (("normal", [NKEY]), ("none", []), ("nofeat", [ITE_NOFEAT])):
        sc.append({"name": f"double-click {nm2}", "kind": "double_click", "chip": {"file": f0, "edits": []},
                   "devices": devs, "answers": [], "repo": "real", "model_name": DMI})
        sc.append({"name": f"flow check {nm2}", "kind": "flow_check", "devices": devs, "model_name": DMI})
    sc.append({"name": "flow check stuck", "kind": "flow_check", "devices": [ITE], "model_name": DMI})
    names = [s["name"] for s in sc]
    assert len(names) == len(set(names))
    return sc


# ----------------------------------------------------------------------------- running one

class RecSim(T.SimChip):
    def __init__(self, img, flaky=None):
        super().__init__(img)
        self.h = hashlib.sha256()
        self.flaky = flaky
        self.pending = None

    def set_feature(self, p):
        p = bytes(p)
        self.h.update(b"S" + len(p).to_bytes(2, "little") + p)
        if self.flaky is not None and p[0] == 0xC0 and self.pending == self.flaky:
            return
        super().set_feature(p)

    def get_feature(self):
        r = super().get_feature()
        self.h.update(b"G" + len(r).to_bytes(2, "little") + r)
        return r


def build_chip(spec):
    img = bytearray(T.load_image(os.path.join(ROOT, spec["file"]))[0])
    for e in spec["edits"]:
        if e[0] == "or":
            img[e[1]] |= e[2]
        elif e[0] == "xor":
            img[e[1]] ^= e[2]
        elif e[0] == "fill":
            img[e[1]:e[2]] = bytes([e[3]]) * (e[2] - e[1])
        elif e[0] == "bytes":
            b = bytes.fromhex(e[2])
            img[e[1]:e[1] + len(b)] = b
    return bytes(img)


def make_get(repo):
    def get(url):
        if repo == "offline":
            raise OSError("no network")
        name = url.split("/firmware/", 1)[1]
        if name == "index.json":
            if repo == "empty":
                return b"[]"
            return open(os.path.join(ROOT, "tests", "index-0.6.0.json"), "rb").read()
        return open(os.path.join(ROOT, "firmware", name), "rb").read()
    return get


class A:
    pass


def run(s):
    tmp = tempfile.mkdtemp(prefix="itefix-golden-")
    out, err = io.StringIO(), io.StringIO()
    res = {"name": s["name"]}
    sim = RecSim(build_chip(s["chip"]), s.get("flaky")) if "chip" in s else None
    answers = list(s.get("answers", []))
    asked = []

    def inp(prompt=""):
        asked.append(prompt)
        out.write(prompt)
        return answers.pop(0) if answers else ""

    get = make_get(s.get("repo", "real"))
    saved = {}

    def patch(obj, name, val):
        saved.setdefault((obj, name), getattr(obj, name))
        setattr(obj, name, val)

    patch(T.time, "sleep", lambda *_: None)
    patch(T.time, "time", lambda: 1000.0)
    patch(T.time, "strftime", lambda fmt, *a: fmt.replace("%Y%m%d", "20261217").replace("%H%M%S", "120000"))
    patch(T, "model_name", lambda: s.get("model_name", DMI))
    patch(T, "user_home", lambda: tmp)
    devs = [tuple(d) for d in s.get("devices", [])]
    patch(T, "find_devices", lambda: list(devs))
    patch(T.Chip, "_open", staticmethod(lambda wait=30: sim))
    patch(T.os, "geteuid", lambda: 0 if s.get("root", True) else 1000)
    patch(builtins, "input", inp)
    patch(T.sys, "stdout", out)
    patch(T.sys, "stderr", err)
    rd = T.run_fix.__defaults__
    T.run_fix.__defaults__ = (get, True, inp, None, None)
    rc, exit_ = None, None
    try:
        k = s["kind"]
        a = A()
        if k == "info":
            a.file = s["file"]
            rc = T.cmd_info(a)
        elif k == "fix":
            prog, facts = [], {}
            res["progress"], res["facts"] = prog, facts
            rc = T.run_fix(T.Chip(transport=sim), s["yes"], get=get, backup=False, ask=inp,
                           progress=(lambda d, t: prog.append([d, t])) if s.get("progress") else None, facts=facts)
        elif k in ("refresh", "flash", "check", "auto"):
            a.ref = a.image = s["ref"]
            a.slots, a.yes = s.get("slots", "A"), s.get("yes", False)
            rc = {"refresh": T.cmd_refresh, "flash": T.cmd_flash, "check": T.cmd_check, "auto": T.cmd_auto}[k](a)
        elif k == "cmdfix":
            a.yes = s["yes"]
            rc = T.cmd_fix(a)
        elif k == "status":
            rc = T.cmd_status(a)
        elif k == "dump":
            a.output, a.passes = os.path.join(tmp, "dump.bin"), s["passes"]
            rc = T.cmd_dump(a)
            res["file"] = hashlib.sha256(open(a.output, "rb").read()).hexdigest()
        elif k == "double_click":
            rc = T.double_click_mode(devices=devs, chip=T.Chip(transport=sim), get=get, inp=inp, backup=False)
        elif k == "flow":
            events, seen = [], []

            def on(ev, **info):
                if ev == "state":
                    events.append("state " + info["state"])
                elif ev == "progress":
                    events.append(f"progress {info['done']}/{info['total']}")
                else:
                    events.append(f"result {info['outcome']}")
                    res["text"] = info["text"]

            def confirm(facts):
                seen.append(json.loads(json.dumps(facts)))
                return s["confirm"]
            fl = T.Flow(devices=devs, chip=T.Chip(transport=sim), get=get, backup=False, on=on, confirm=confirm)
            res["outcome"] = fl.fix()
            res["events"] = events
            res["confirm_facts"] = seen
            res["facts"] = json.loads(json.dumps(fl.facts))
        elif k == "flow_check":
            events = []
            fl = T.Flow(devices=devs, on=lambda ev, **info: events.append(f"{ev} {info.get('state')}"))
            res["outcome"] = fl.check()
            res["events"] = events
    except SystemExit as e:
        exit_ = e.code
    finally:
        T.run_fix.__defaults__ = rd
        for (obj, name), val in saved.items():
            setattr(obj, name, val)
    norm = lambda t: t.replace(tmp, "<TMP>")
    res.update({"out": norm(out.getvalue()), "err": norm(err.getvalue()), "rc": rc, "exit": exit_,
                "asked": asked})
    if sim is not None:
        res["trace"] = sim.h.hexdigest()
        res["mem"] = hashlib.sha256(bytes(sim.mem)).hexdigest()
    if "facts" in res:
        res["facts"].pop("backup", None)
        res["facts"] = json.loads(json.dumps(res["facts"]))
    import shutil
    shutil.rmtree(tmp, ignore_errors=True)
    return res


if __name__ == "__main__":
    what = sys.argv[2]
    sp = os.path.join(ROOT, "tests", "scenarios.json")
    if what == "scenarios":
        os.makedirs(os.path.dirname(sp), exist_ok=True)
        sc = scenarios()
        with open(sp, "w") as f:
            f.write("[\n" + ",\n".join(json.dumps(x, separators=(",", ":")) for x in sc) + "\n]\n")
        print(len(sc), "scenarios")
    elif what == "golden":
        sc = json.load(open(sp))
        only = sys.argv[3:]
        if only:
            sc = [x for x in sc if any(o in x["name"] for o in only)]
        with multiprocessing.get_context("fork").Pool() as pool:
            res = pool.map(run, sc, chunksize=4)
        if only:
            print(json.dumps(res, indent=1))
        else:
            with open(os.path.join(ROOT, "tests", "golden.json"), "w") as f:
                f.write("[\n" + ",\n".join(json.dumps(x, separators=(",", ":"), ensure_ascii=False) for x in res) + "\n]\n")
            print(len(res), "results")
