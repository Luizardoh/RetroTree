#!/usr/bin/env python3
"""Report possible secrets and personal paths without printing their values."""
import re
import subprocess
from pathlib import Path


def git(*args):
    return subprocess.check_output(["git", *args])


RULES = {
    "private key": rb"-----BEGIN (?:[A-Z ]+ )?PRIVATE KEY-----",
    "GitHub token": rb"\b(?:gh[pousr]_[A-Za-z0-9_]{20,}|github_pat_[A-Za-z0-9_]{20,})",
    "AWS access key": rb"\b(?:AKIA|ASIA)[A-Z0-9]{16}\b",
    "credential URL": rb"https?://[^/\s:@]+:[^/\s@]+@",
    "Windows user path": rb"(?i)[a-z]:[\\/]+Users[\\/]+[^\\/\s\"']+",
    "Unix home path": rb"/(?:home|Users)/[A-Za-z0-9._-]+/",
}


def scan(label, data):
    if b"\0" in data[:8192]:
        return 0
    matches = [name for name, pattern in RULES.items() if re.search(pattern, data)]
    if matches:
        print(label, "=>", ", ".join(matches))
    return len(matches)


def main():
    findings = 0
    seen = set()
    for commit in git("rev-list", "--all").decode().splitlines():
        for entry in git("ls-tree", "-rz", commit).split(b"\0"):
            if not entry:
                continue
            header, path = entry.split(b"\t", 1)
            _, kind, oid = header.split()
            if kind != b"blob" or oid in seen:
                continue
            seen.add(oid)
            findings += scan(f"{commit[:8]}:{path.decode(errors='replace')}", git("cat-file", "blob", oid.decode()))
    paths = git("ls-files", "--cached", "--others", "--exclude-standard", "-z").split(b"\0")
    for name in set(paths):
        if name:
            path = Path(name.decode(errors="surrogateescape"))
            if path.is_file():
                findings += scan(f"working:{path}", path.read_bytes())
    emails = set(git("log", "--all", "--format=%ae%n%ce").decode().splitlines())
    public = sum(email.lower().endswith("@users.noreply.github.com") for email in emails)
    print(f"Commit email identities: {len(emails)} total, {public} GitHub noreply, {len(emails)-public} other")
    print(f"Pattern findings: {findings}. Review history and binary assets manually.")
    raise SystemExit(bool(findings))


if __name__ == "__main__":
    main()
