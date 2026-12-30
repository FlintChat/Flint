#!/usr/bin/env python3
"""Fail-closed gate for the accepted Windows certificate transition."""
from __future__ import annotations
import argparse

def windows_transition_allows_publish(windows_enabled: bool, accepted: str | None) -> bool:
    return (not windows_enabled) or accepted == "true"

if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--windows", choices=("true", "false"), required=True)
    parser.add_argument("--accepted", default="")
    args = parser.parse_args()
    raise SystemExit(0 if windows_transition_allows_publish(args.windows == "true", args.accepted) else 1)
