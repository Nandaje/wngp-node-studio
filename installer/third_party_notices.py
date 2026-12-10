"""Build the installer notice file from Cargo's Windows target metadata."""

import json
import sys
from collections import defaultdict
from pathlib import Path


def main() -> None:
    metadata = json.load(sys.stdin)
    workspace = set(metadata["workspace_members"])
    packages = sorted(
        (package for package in metadata["packages"] if package["id"] not in workspace),
        key=lambda package: (package["name"], package["version"]),
    )
    texts = defaultdict(list)
    lines = ["Third-party Rust dependencies", ""]
    for package in packages:
        label = f'{package["name"]} {package["version"]}'
        license_id = package["license"] or "See the upstream package's license file"
        source = package["repository"] or f'https://crates.io/crates/{package["name"]}/{package["version"]}'
        lines.append(f"{label} ({license_id})  {source}")
        root = Path(package["manifest_path"]).parent
        files = {
            item
            for item in root.iterdir()
            if item.is_file()
            and item.name.upper().split(".")[0].startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))
        }
        if package["license_file"]:
            files.add(root / package["license_file"])
        for file in sorted(files):
            contents = file.read_text(encoding="utf-8", errors="replace").strip()
            texts[contents].append(f"{label} — {file.name}")

    for contents, sources in texts.items():
        lines.extend(["", "-----", *sources, "", contents])

    output = Path("release/THIRD-PARTY-NOTICES.txt")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
