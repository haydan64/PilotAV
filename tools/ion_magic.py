"""Merge Ion rebuild data into a new PilotAV archive. Never overwrite the source."""
import argparse
import csv
import io
import json
from pathlib import Path
from zipfile import ZipFile


def read_text(archive, name):
    if archive.getinfo(name).file_size > 16 * 1024 * 1024:
        raise ValueError(f"{name} exceeds import limit")
    return archive.read(name).decode("utf-8-sig")


def convert(show, data, rows):
    fixtures = show["patch"]["fixtures"]
    groups = show["patch"]["groups"]
    sheets = show.setdefault("magic", [])
    for group in data["groups"]:
        key = str(group["number"])
        members = [n for n in group["channels"] if str(n) in fixtures]
        missing = [n for n in group["channels"] if str(n) not in fixtures]
        if missing:
            print(f"Group {key} omitted unpatched channels {missing}")
        if not members or (key in groups and groups[key] != members):
            raise ValueError(f"Empty or conflicting group {key}")
        groups[key] = members

    palettes = {}
    for row in rows:
        param = row["PARAMETER_TYPE_AS_TEXT"].lower()
        if row["TARGET_TYPE_AS_TEXT"] != "Color_Palette" or param not in ("red", "green", "blue", "white"):
            continue
        channel = row["CHANNEL"]
        value = float(row["LEVEL"])
        if param not in show["base"].get(channel, {}) or not 0 <= value <= 100:
            raise ValueError(f"Check {param} on channel {channel}")
        entry = palettes.setdefault(int(row["TARGET_ID"]), {}).setdefault(channel, {})
        if param in entry:
            raise ValueError("Duplicate palette level")
        entry[param] = value

    kinds = {"Group": "group", "Channel": "fixture", "Color_Palette": "colorPalette",
             "Effect": "effect", "Focus_Palette": "focusPalette"}
    symbols = {"012": "spot", "003": "wash", "015": "cyc", "008": "mover"}
    for page in data["sheets"]:
        left, top, width, height = page["viewBox"]
        items = []
        if any(s["name"].casefold() == page["name"].casefold() for s in sheets):
            raise ValueError(f"Sheet already exists: {page['name']}")
        for obj in sorted(page["objects"], key=lambda x: x["order"]):
            kind = kinds[obj["targetType"]]
            target = obj["targetNumber"]
            shape = "oval" if obj["objectType"] == "Ellipse" else "button"
            if kind == "fixture":
                if str(target) not in fixtures:
                    raise ValueError(f"Missing channel {target}")
                shape = symbols.get(Path(obj["symbol"]).name[:3], "spot")
            if kind == "group" and str(target) not in groups:
                raise ValueError(f"Missing group {target}")
            w, h = int(obj["width"]), int(obj["height"])
            item = dict(kind=kind, id=target, shape=shape, label=obj["label"], color=obj["fill"],
                        x=obj["centerX"] - left - w / 2, y=obj["centerY"] - top - h / 2,
                        w=w, h=h, angle=int(obj["rotationDegrees"]))
            if kind == "colorPalette":
                item["levels"] = palettes[target]
            items.append(item)
        print(page["name"], len(items), "objects")
        sheets.append(dict(name=page["name"], width=width, height=height, responsive=False, items=items))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("rebuild", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with ZipFile(args.source) as original, ZipFile(args.rebuild) as reference:
        doc = json.loads(read_text(original, "show.json"))
        if doc["version"] != 1:
            raise ValueError("Expected version 1 show")
        convert(doc["show"], json.loads(read_text(reference, "MagicSheets.json")),
                csv.DictReader(io.StringIO(read_text(reference, "PaletteLevels.csv"))))
        with ZipFile(args.output, "x") as out:
            out.writestr("show.json", json.dumps(doc, allow_nan=False))
            for entry in original.infolist():
                if entry.filename.startswith("history/"):
                    out.writestr(entry.filename, original.read(entry))
            out.writestr(f"history/{args.source.stat().st_mtime_ns // 1000000}.json", original.read("show.json"))


if __name__ == "__main__":
    main()
