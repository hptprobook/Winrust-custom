"""Collect notices for the exact Windows dependency graph of the shipped executables."""
import subprocess
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
out = Path(sys.argv[1])
target = "x86_64-pc-windows-gnullvm"
packages = {}
for folder, flags in (("host", []), ("engine", ["-p", "frame-tools"]),
                      ("winrust", ["-p", "topbar", "-p", "rust-explorer"])):
    def cargo(*args):
        return subprocess.check_output(["cargo", *args, "--locked", "--offline"],
                                       cwd=root / folder, text=True)
    names = {tuple(line.split()[:2]) for line in cargo(
        "tree", "--target", target, "--prefix", "none", "-e", "normal", *flags).splitlines() if line.strip()}
    # Use only installed registry sources. Never copy paths from tree output.
    for name, version in names:
        version = version.removeprefix("v")
        if name.startswith("frame-") or name in ("winapril", "rid-core", "rust-glass", "winrust-picker", "winrust-common", "topbar", "rust-explorer"):
            continue
        packages[name, version] = True

import os
import tomllib
registry = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry/src"
with (out / "Cargo-NOTICES.txt").open("w", encoding="utf8") as f:
    for name, version in sorted(packages):
        paths = list(registry.glob(f"*/{name}-{version}"))
        if not paths:
            raise RuntimeError(f"Missing sources for {name} {version}")
        directory = paths[0]
        package = tomllib.loads((directory / "Cargo.toml").read_text())["package"]
        print(f"\n{name} {version}  {package.get('license', '')}", file=f)
        print(f"https://crates.io/api/v1/crates/{name}/{version}/download", file=f)
        files = [p for p in directory.iterdir() if p.name.lower().startswith(
            ("licence", "license", "copying", "notice", "copyright")) and p.is_file()]
        if not files:
            print("Authors:", ", ".join(package.get("authors", [])), file=f)
        for path in sorted(files):
            print(path.read_text(encoding="utf8", errors="replace"), file=f)
