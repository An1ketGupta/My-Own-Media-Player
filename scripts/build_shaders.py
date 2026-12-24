"""Compile src/engine/ffi/shaders/controls.hlsl with the Windows SDK. Run it after changing that file."""
import subprocess
import sys
from pathlib import Path

FOLDER = Path(__file__).resolve().parent.parent / "src/engine/ffi/shaders"
KITS = Path("C:/Program Files (x86)/Windows Kits/10/bin")


def main() -> int:
    compilers = sorted(KITS.glob("*/x64/fxc.exe"))
    if not compilers:
        print("fxc.exe was not found. Install the Windows SDK.", file=sys.stderr)
        return 1
    for entry, profile in (("corners", "vs_4_0"), ("pixels", "ps_4_0")):
        # Without debug information and reflection data, so that the same source gives the same file.
        command = [compilers[-1], "/nologo", "/O3", "/Qstrip_debug", "/Qstrip_reflect", "/T", profile,
                   "/E", entry, "/Fo", FOLDER / f"{entry}.cso", FOLDER / "controls.hlsl"]
        if subprocess.run(command).returncode:
            return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
