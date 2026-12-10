"""Fix the old xattr crate's Linux errno alias in the isolated Flatpak build."""

import json
import sys
from pathlib import Path

packages = json.load(sys.stdin)["packages"]
xattr = next(package for package in packages if (package["name"], package["version"]) == ("xattr", "0.2.3"))
source = Path(xattr["manifest_path"]).parent / "src/sys/mod.rs"
contents = source.read_text(encoding="utf-8")
original = "::libc::ENOATTR;"
replacement = "::libc::ENODATA;"
if original in contents:
    source.write_text(contents.replace(original, replacement), encoding="utf-8")
elif replacement not in contents:
    raise RuntimeError("The expected xattr errno definition was not found")
