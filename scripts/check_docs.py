"""Check local Markdown links and fenced blocks using only the Python standard library."""
from pathlib import Path
import re
import sys
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent.parent
LINK = re.compile(r"(?<!!)\[[^\]]+\]\(([^)]+)\)")


def main() -> int:
    errors: list[str] = []
    files = [*ROOT.glob("*.md"), *ROOT.joinpath("docs").rglob("*.md"),
             *ROOT.joinpath("verification").rglob("*.md"),
             *ROOT.joinpath("benchmarks").rglob("*.md"),
             *ROOT.joinpath("packaging").rglob("*.md")]
    for path in sorted(files):
        fence = None
        for number, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            marker = re.match(r"^\s*(`{3,}|~{3,})", line)
            if marker:
                value = marker.group(1)
                if fence is None:
                    fence = value
                elif value[0] == fence[0] and len(value) >= len(fence):
                    fence = None
                continue
            if fence is not None:
                continue
            for match in LINK.finditer(line):
                target = match.group(1).strip().strip("<>")
                if re.match(r"^[a-zA-Z][a-zA-Z0-9+.-]*:", target) or target.startswith("#"):
                    continue
                target = unquote(target.split("#", 1)[0])
                if target and not (path.parent / target).exists():
                    errors.append(f"{path.relative_to(ROOT)}:{number}: missing target {target}")
        if fence is not None:
            errors.append(f"{path.relative_to(ROOT)}: unclosed code fence")
    for error in errors:
        print(error, file=sys.stderr)
    print(f"Checked {len(files)} Markdown files: {len(errors)} errors.")
    return 1 if errors else 0


if __name__ == "__main__":
    raise SystemExit(main())
