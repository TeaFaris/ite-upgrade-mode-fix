#!/usr/bin/env python3
"""writes docs/models/: one page per laptop model, from firmware/index.json and tools/models_extra.json,
so people who search for their exact model find the fix.
run it after make_index.py:  python3 tools/make_pages.py   (--check: only tell if something would change)"""
import json
import os
import sys

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
OUT = os.path.join(ROOT, "docs", "models")
REPO = "https://github.com/TeaFaris/ite-upgrade-mode-fix"
EXE = REPO + "/releases/latest/download/itefix.exe"

# model code prefix -> what ASUS sells it as. longest prefix wins
FAMILIES = {
    "G614": "ROG Strix G16", "G615": "ROG Strix G16", "G814": "ROG Strix G18", "G815": "ROG Strix G18",
    "G634": "ROG Strix SCAR 16", "G635": "ROG Strix SCAR 16", "G834": "ROG Strix SCAR 18", "G835": "ROG Strix SCAR 18",
    "G713": "ROG Strix G17", "G733": "ROG Strix SCAR 17", "G533": "ROG Strix SCAR 15",
    "GA401": "ROG Zephyrus G14", "GA402": "ROG Zephyrus G14", "GA503": "ROG Zephyrus G15",
    "GU603Z": "ROG Zephyrus M16", "GU603V": "ROG Zephyrus G16", "GU605": "ROG Zephyrus G16",
    "GX650": "ROG Zephyrus Duo 16", "H7606": "ProArt P16",
}


def family(model):
    best = max((p for p in FAMILIES if model.startswith(p)), key=len, default=None)
    return FAMILIES[best] if best else "ROG"


def issue_links(nums):
    return ", ".join(f"[#{n}]({REPO}/issues/{n})" for n in nums)


def facts(model, files, extra):
    out = []
    clean = [e for e in files if "OK" in (e["app_a"], e["app_b"])]
    if clean:
        out.append("**clean firmware in this project.** `itefix fix` picks the right file by itself, even if the "
                   "firmware on your chip is completely gone:")
        out.append("")
        for e in sorted(clean, key=lambda e: e["version"]):
            ok = [s for s, v in (("A", e["app_a"]), ("B", e["app_b"])) if v == "OK"]
            what = "both copies clean" if len(ok) == 2 else f"only app {ok[0]} is clean, only that copy is used"
            src = "official ASUS firmware" if e["source"].startswith("ASUS") else e["source"]
            out.append(f"- .{e['version']}: {src}, {what} ([file]({REPO}/blob/main/firmware/{e['file']}))")
    else:
        out.append("**no clean firmware for this model in the project yet.** itefix still reads the chip first. if "
                   "only one of the two copies on it leaked and the other is fine, it writes the good one back fresh, "
                   "sometimes that's enough. if it says \"no clean dump\", nothing was written: open an issue with "
                   "your backup file. the leaked bit can often be found by hand "
                   f"(like in [#11]({REPO}/issues/11), [#13]({REPO}/issues/13), [#14]({REPO}/issues/14)).")
    if extra:
        out.append("")
        label = {"fixed": "fixed before", "open": "being looked at"}[extra["status"]]
        where = f" ({issue_links(extra['issues'])})" if extra["issues"] else ""
        out.append(f"**{label}:** {extra['note']}{where}.")
    return out


def page(model, files, extra):
    fam = family(model)
    aka = extra.get("aka", []) if extra else []
    names = f"{model} ({', '.join(aka)})" if aka else model
    title = f"ASUS {fam} {model} keyboard not working, ITE Upgrade Mode fix"
    desc = (f"ASUS {fam} {names} built-in keyboard dead, even in BIOS, 048D:89DB ITE Upgrade Mode in Device "
            f"Manager. what I know about this model and a free tool that fixes it on Windows and Linux.")
    lines = [
        "---",
        f"title: \"{title}\"",
        f"description: \"{desc}\"",
        f"tagline: \"keyboard dead, even in BIOS? what I know about the {model} and how to fix it\"",
        "lang: en",
        "---",
        "",
        f"# {fam} {names}: keyboard not working",
        "",
        f"the built-in keyboard of your {model} is dead everywhere, even in BIOS, the touchpad still works, and "
        "Device Manager shows `HID\\VID_048D&PID_89DB` (\"ITE Upgrade Mode\")? then the keyboard controller is "
        "stuck in its update mode. it often comes back by itself after about 10 minutes. why that happens is on "
        "the [main page](../).",
        "",
        f"## what I know about the {model}",
        "",
        *facts(model, files, extra),
        "",
        "## fix it on Windows",
        "",
        "1. plug in the charger",
        f"2. download [itefix.exe]({EXE}) and open it. if Windows says \"Windows protected your PC\": "
        "click **More info**, then **Run anyway** (the program isn't signed, that costs money every year)",
        "3. the window checks the keyboard chip. click **Repair keyboard**, it saves a backup and asks before "
        "writing: click **Write**",
        "4. when it's done: hold Shift, click Shut down, wait 30 s, turn on",
        "",
        "Linux and the details: [step by step guide](" + REPO + "/blob/main/GUIDE.md). "
        "if it doesn't work, [open an issue](" + REPO + "/issues), I'll help.",
        "",
        "[all models](./)",
        "",
    ]
    return "\n".join(lines)


def index_page(models):
    lines = [
        "---",
        "title: \"ASUS ROG laptops with a dead keyboard (ITE Upgrade Mode 048D:89DB), by model\"",
        "description: \"which ASUS ROG and ProArt laptops itefix knows: clean keyboard firmware in the project, "
        "models already fixed, models being looked at.\"",
        "lang: en",
        "---",
        "",
        "# models",
        "",
        "every laptop I know something about. if yours isn't here, run itefix anyway: it reads the chip first, says "
        "what it can do and writes nothing without asking. [main page](../)",
        "",
    ]
    by_family = {}
    for m in models:
        by_family.setdefault(family(m), []).append(m)
    for fam in sorted(by_family):
        lines.append(f"**{fam}:** " + ", ".join(f"[{m}]({m}.html)" for m in sorted(by_family[fam])))
        lines.append("")
    return "\n".join(lines)


def build():
    index = json.load(open(os.path.join(ROOT, "firmware", "index.json")))
    extra = {e["model"]: e for e in json.load(open(os.path.join(ROOT, "tools", "models_extra.json")))}
    files = {}
    for e in index:
        files.setdefault(e["model"], []).append(e)
    models = sorted(set(files) | set(extra))
    pages = {f"{m}.md": page(m, files.get(m, []), extra.get(m)) for m in models}
    pages["index.md"] = index_page(models)
    return pages


def main():
    check = "--check" in sys.argv
    pages = build()
    changed = []
    os.makedirs(OUT, exist_ok=True)
    for name, text in pages.items():
        path = os.path.join(OUT, name)
        old = open(path).read() if os.path.exists(path) else None
        if old != text:
            changed.append(name)
            if not check:
                open(path, "w").write(text)
    stale = [n for n in os.listdir(OUT) if n.endswith(".md") and n not in pages]
    for n in stale:
        changed.append(n)
        if not check:
            os.remove(os.path.join(OUT, n))
    if check:
        if changed:
            print("would change: " + ", ".join(sorted(changed)))
            return 1
        print(f"{len(pages)} pages up to date")
        return 0
    print(f"{len(pages)} pages, {len(changed)} changed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
