"""Build a new PilotAV show offline from a single-part Ion patch and a slot map."""
import argparse
import csv
import json
from pathlib import Path
import subprocess


def convert(lines, profiles):
    fixtures = {}
    for row in csv.DictReader(lines):
        channel = int(row["Channel"])
        if channel < 1 or channel in fixtures or row["Part"] != "1":
            raise ValueError(f"Duplicate, invalid or multipart channel {channel}")
        model = row["Fixture"]
        if model not in profiles:
            raise ValueError(f"Missing DMX profile for {model!r}")
        fields = [row[k] for k in ("Universe", "DMX Address", "Absolute Address")]
        if fields == ["", "", ""]:
            universe = address = 0
        else:
            universe, address, absolute = map(int, fields)
            if (not 1 <= universe <= 63999 or not 1 <= address <= 512
                    or (universe - 1) * 512 + address != absolute):
                raise ValueError(f"Inconsistent address on channel {channel}")
        fixtures[channel] = dict(label=row["Label"], model=model, profile=profiles[model],
                                 universe=universe, address=address)
    if not fixtures:
        raise ValueError("No fixtures")
    return dict(fixtures=fixtures, groups={}, routes={})


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("csv", type=Path)
    parser.add_argument("profiles", type=Path, help="JSON object mapping fixture names to slot lists")
    parser.add_argument("output", type=Path)
    parser.add_argument("--engine", type=Path, required=True)
    parser.add_argument("--source", type=Path, help="Optional existing show to extend in the new file")
    args = parser.parse_args()
    profiles = json.loads(args.profiles.read_text(encoding="utf-8-sig"))
    with args.csv.open(encoding="utf-8-sig", newline="") as source:
        patch = convert(source, profiles)
    command = [args.engine.resolve(), "--create-from-patch", args.output]
    if args.source:
        command.append(args.source)
    subprocess.run(command, input=json.dumps(patch).encode(), check=True)


if __name__ == "__main__":
    main()
