"""Build the installer notice file from Cargo's Windows target metadata."""

import json
import sys
import tarfile
from collections import defaultdict
from pathlib import Path


def is_notice(name: str) -> bool:
    return name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT"))


def license_texts(root: Path, declared: str | None) -> dict[str, str]:
    files = {
        item.name: item.read_text(encoding="utf-8", errors="replace").strip()
        for item in root.iterdir()
        if item.is_file() and is_notice(item.name)
    }
    if declared and (root / declared).is_file():
        files[declared] = (root / declared).read_text(encoding="utf-8", errors="replace").strip()
    if root.parent.parent.name == "src":
        archive = root.parents[2] / "cache" / root.parent.name / f"{root.name}.crate"
        if archive.is_file():
            with tarfile.open(archive, "r:gz") as package:
                for member in package:
                    relative = member.name.partition("/")[2]
                    if member.isfile() and (relative == declared or ("/" not in relative and is_notice(relative))):
                        files[relative] = package.extractfile(member).read().decode("utf-8", errors="replace").strip()
    return files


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
        for name, contents in sorted(license_texts(root, package["license_file"]).items()):
            texts[contents].append(f"{label} — {name}")

    for contents, sources in texts.items():
        lines.extend(["", "-----", *sources, "", contents])

    output = Path("release/THIRD-PARTY-NOTICES.txt")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text("\n".join(lines) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
