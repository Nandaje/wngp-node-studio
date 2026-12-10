"""Install the Studio model downloader on a WanGP server."""

import argparse
import json
from pathlib import Path
from shutil import copyfile
from tempfile import NamedTemporaryFile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("wangp", type=Path, help="WanGP installation directory")
    parser.add_argument("--config", type=Path, help="Optional alternate wgp_config.json")
    args = parser.parse_args()
    root = args.wangp.resolve()
    if not (root / "wgp.py").is_file() or not (root / "plugins").is_dir():
        parser.error("Choose the WanGP installation directory.")

    config_path = (args.config or root / "wgp_config.json").resolve()
    config = json.loads(config_path.read_text(encoding="utf-8-sig"))
    enabled = config.setdefault("enabled_plugins", [])
    source = Path(__file__).resolve().parent / "wngp_node_studio"
    destination = root / "plugins" / source.name
    destination.mkdir(exist_ok=True)
    for name in ("__init__.py", "plugin.py", "plugin_info.json", "checkpoints.py"):
        copyfile(source / name, destination / name)

    if source.name not in enabled:
        enabled.append(source.name)
        with NamedTemporaryFile(mode="w", encoding="utf-8", dir=config_path.parent, delete=False) as file:
            json.dump(config, file, ensure_ascii=False, indent=2)
            file.write("\n")
        Path(file.name).replace(config_path)
    print("Installed the Studio model-download plugin. Restart WanGP to load it.")


if __name__ == "__main__":
    main()
