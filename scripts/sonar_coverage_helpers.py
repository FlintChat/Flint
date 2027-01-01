#!/usr/bin/env python3
"""Small, testable helpers used by the SonarQube coverage import workflow."""
from __future__ import annotations

import argparse
import json
from pathlib import Path
import xml.etree.ElementTree as ET


def validate_backend_audit(report: Path, root: Path) -> None:
    """Require one repo-relative record per audit module, including unexecuted ones."""
    directory = root / "server/scripts/backend_audit"
    expected = {
        source.relative_to(root).as_posix()
        for source in directory.glob("*.py")
        if not source.name.startswith("test_")
    }
    _validate_records(ET.parse(report), root, expected)


def normalize_screenshare_tools(report: Path, root: Path) -> None:
    """Check all three measured scripts against the scanner checkout."""
    tree = ET.parse(report)
    expected = {f"screenshare/scripts/{name}.py" for name in ("package-runtime", "headless-checks", "task-report")}
    _validate_records(tree, root, expected)
    sources = tree.findall("./sources/source")
    if len(sources) != 1 or (sources[0].text or "").strip() not in ("", "."):
        raise ValueError("ScreenShare coverage must be relative to the repository root")
    for entry in tree.findall("./packages/package/classes/class"):
        if not any(int(line.attrib["hits"]) for line in entry.findall("./lines/line")):
            raise ValueError(f"No executed coverage lines for {entry.attrib['filename']}")
    sources[0].text = "."
    tree.write(report, encoding="utf-8", xml_declaration=True)


def normalize_migrations(report: Path, root: Path) -> None:
    """Map the isolated /app migration tree onto tracked server/ paths."""
    tree = ET.parse(report)
    expected = {
        source.relative_to(root).as_posix()
        for source in (root / "server/migrations").rglob("*.py")
    }
    for entry in tree.findall("./packages/package/classes/class"):
        entry.set("filename", "server/" + entry.get("filename", ""))
    _validate_records(tree, root, expected)
    for source in tree.findall("./sources/source"):
        source.text = "."
    tree.write(report, encoding="utf-8", xml_declaration=True)


def _validate_records(tree: ET.ElementTree, root: Path, expected: set[str]) -> None:
    classes = tree.findall("./packages/package/classes/class")
    names = [entry.get("filename") for entry in classes]
    if not expected or set(names) != expected or len(names) != len(expected):
        raise ValueError("Coverage source set is incomplete, duplicated or misaligned")
    executed = False
    for entry in classes:
        filename = entry.attrib["filename"]
        size = len((root / filename).read_bytes().splitlines())
        seen = set()
        for line in entry.findall("./lines/line"):
            number = int(line.get("number", "0"))
            hits = int(line.get("hits", "-1"))
            if not 1 <= number <= size or number in seen or hits < 0:
                raise ValueError(f"Invalid coverage record for {filename} at line {number}")
            seen.add(number)
            executed |= hits > 0
        if not seen:
            raise ValueError(f"Missing coverage lines for {filename}")
    if not executed:
        raise ValueError("Coverage contains no executed lines")


def filter_compile_commands(entries: list[dict]) -> list[dict]:
    """Keep compiler-driver entries and normalize them for Sonar's compiler probe."""
    filtered = []
    for entry in entries:
        arguments = entry.get("arguments", [])
        if "-cc1" in arguments:
            continue
        normalized = []
        skip_next = False
        # Bear records Clang's internal driver invocation as well as the
        # compiler-driver command.  Sonar probes the retained command and
        # fails when internal/plugin flags are still present.  Remove output,
        # coverage and driver-internal pairs while retaining include paths,
        # defines, language and target flags needed for a real probe.
        takes_value = {
            "-o", "-MF", "-MT", "-MQ", "-Xclang", "-Xlinker",
            "-include-pch", "-fprofile-remapping-file",
        }
        drop_exact = {"-fcoverage-mapping", "-Winvalid-pch"}
        drop_prefixes = ("-fprofile-instr-generate=", "-fprofile-use=", "-fprofile-sample-use=")
        for argument in arguments:
            if skip_next:
                skip_next = False
                continue
            if argument in takes_value:
                skip_next = True
                continue
            if argument in drop_exact or argument.startswith(drop_prefixes):
                continue
            normalized.append(argument)
        filtered.append({**entry, "arguments": normalized})
    if not filtered:
        raise ValueError("compile database contains no compiler-driver entries")
    return filtered


def prune_jacoco_reports(reports: list[Path], source_roots: list[Path]) -> set[str]:
    """Remove coverage entries whose source file is outside the repository roots."""
    removed: set[str] = set()
    for report in reports:
        tree = ET.parse(report)
        root = tree.getroot()
        for package in root.findall(".//package"):
            package_name = package.get("name", "")
            for element_name in ("class", "sourcefile"):
                for element in list(package.findall(element_name)):
                    source_name = element.get("sourcefilename") or element.get("name") or ""
                    relative = Path(*package_name.split("/")) / source_name
                    if not any((source_root / relative).is_file() for source_root in source_roots):
                        package.remove(element)
                        removed.add(f"{package_name}/{source_name}")
        tree.write(report, encoding="utf-8", xml_declaration=True)
    return removed


def prune_jacoco_report(report: Path, source_roots: list[Path]) -> set[str]:
    return prune_jacoco_reports([report], source_roots)


def _validated_path(value: Path, *, must_exist: bool, must_be_file: bool = False) -> Path:
    """Resolve a CLI path and reject traversal components before file access."""
    if any(part == ".." for part in value.parts):
        raise ValueError(f"path traversal is not allowed: {value}")
    resolved = value.expanduser().resolve(strict=must_exist)
    if must_exist and not resolved.exists():
        raise ValueError(f"path does not exist: {resolved}")
    if must_be_file and not resolved.is_file():
        raise ValueError(f"expected a regular file: {resolved}")
    return resolved


def _run_filter_compile_commands(args: argparse.Namespace) -> int:
    input_path = _validated_path(args.input, must_exist=True, must_be_file=True)
    output_path = _validated_path(args.output, must_exist=False)
    if input_path == output_path:
        raise ValueError("input and output paths must be different")
    output_path.parent.mkdir(parents=True, exist_ok=True)
    entries = json.loads(input_path.read_text(encoding="utf-8"))
    output_path.write_text(
        json.dumps(filter_compile_commands(entries), indent=2) + "\n", encoding="utf-8"
    )
    return 0


def _run_prune_jacoco(args: argparse.Namespace) -> int:
    reports = [_validated_path(report, must_exist=True, must_be_file=True) for report in args.reports]
    source_roots = [_validated_path(root, must_exist=True) for root in args.source_root]
    removed = prune_jacoco_reports(reports, source_roots)
    print(f"Removed {len(removed)} external JaCoCo entries")
    for entry in sorted(removed):
        print(f"  {entry}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser()
    subparsers = parser.add_subparsers(dest="command", required=True)
    compile_parser = subparsers.add_parser("filter-compile-commands")
    compile_parser.add_argument("input", type=Path)
    compile_parser.add_argument("output", type=Path)
    jacoco_parser = subparsers.add_parser("prune-jacoco")
    jacoco_parser.add_argument("--source-root", action="append", type=Path, required=True)
    jacoco_parser.add_argument("reports", nargs="*", type=Path)
    args = parser.parse_args()

    if args.command == "filter-compile-commands":
        return _run_filter_compile_commands(args)
    return _run_prune_jacoco(args)


if __name__ == "__main__":
    raise SystemExit(main())
