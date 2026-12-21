"""Check package declarations for every target in the locked Cargo graph."""
import json
import subprocess
import sys
from pathlib import Path

approved = {
    "Zlib OR Apache-2.0 OR MIT", "(Apache-2.0 OR MIT) AND BSD-3-Clause",
    "ISC", "BSD-3-Clause",
    "BSD-2-Clause OR Apache-2.0 OR MIT", "MIT", "Apache-2.0", "MIT OR Apache-2.0", "Apache-2.0 OR MIT",
    "Apache-2.0 OR BSL-1.0", "MIT AND BSD-3-Clause", "MIT/Apache-2.0",
    "MIT OR Apache-2.0 OR LGPL-2.1-or-later", "Unlicense OR MIT",
    "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
    "(MIT OR Apache-2.0) AND Unicode-3.0",
}
graph = json.loads(subprocess.check_output(["cargo", "metadata", "--locked", "--format-version", "1"]))
rows = ["Package | Version | Declared license", "---|---|---"]
for pkg in sorted(graph["packages"], key=lambda p: (p["name"], p["version"])):
    if pkg["id"] in graph["workspace_members"]:
        continue
    symphonia = (pkg["name"] == "symphonia" or pkg["name"].startswith("symphonia-")) and pkg["license"] == "MPL-2.0" and pkg["version"] == "0.5.5"
    if pkg["license"] not in approved and not symphonia:
        sys.exit(f"Review {pkg['name']} ({pkg['license']})")
    rows.append("{name} | {version} | {license}".format(**pkg))
inventory = Path("docs/dependencies.md")
data = "\n".join(rows) + "\n"
if "--write" in sys.argv:
    inventory.write_text(data, encoding="utf8", newline="\n")
elif inventory.read_text(encoding="utf8") != data:
    sys.exit("Review changes, then run tools/licenses.py --write")
print(len(rows)-2, "dependency declarations checked")
