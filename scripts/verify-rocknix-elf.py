#!/usr/bin/env python3
"""Verify the ARM64 executable against the reported ROCKNIX ABI."""
import argparse
import re
import subprocess


def output(*args):
    return subprocess.check_output(args, text=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("executable")
    parser.add_argument("sdl_reference", help="SDL 2.32.10 shared library")
    args = parser.parse_args()
    header = output("readelf", "-hW", args.executable)
    program = output("readelf", "-lW", args.executable)
    dynamic = output("readelf", "-dW", args.executable)
    versions = output("readelf", "--version-info", "-W", args.executable)
    symbols = output("readelf", "--dyn-syms", "-W", args.executable)
    exports = output("nm", "-D", "--defined-only", "--format=posix", args.sdl_reference)
    checks = {
        "ELF64": "ELF64" in header,
        "little endian": "little endian" in header,
        "AArch64": "AArch64" in header,
        "interpreter": "/lib/ld-linux-aarch64.so.1" in program,
        "dynamic SDL2": "libSDL2-2.0.so.0" in dynamic,
    }
    glibc = set(re.findall(r"\bGLIBC_([A-Za-z0-9_.]+)", versions))
    unknown = sorted(v for v in glibc if not re.fullmatch(r"\d+(?:\.\d+)+", v))
    numeric = [tuple(map(int, v.split("."))) for v in glibc if v not in unknown]
    checks["glibc <= 2.40"] = bool(numeric) and not unknown and max(numeric) <= (2, 40)
    required = set(re.findall(r"\bUND\s+(SDL_[A-Za-z0-9_]+)", symbols))
    provided = {line.split()[0].split("@")[0] for line in exports.splitlines() if line.split()}
    missing = sorted(required - provided)
    checks["SDL symbols present in 2.32.10"] = bool(required) and not missing
    for name, ok in checks.items():
        print(f"{'PASS' if ok else 'FAIL'} {name}")
    print("GLIBC versions:", ", ".join(sorted(glibc)))
    print("Missing SDL symbols:", ", ".join(missing) or "none")
    print("=== ELF header ===\n" + header)
    print("=== Program headers ===\n" + program)
    print("=== Dynamic dependencies ===\n" + dynamic)
    print("=== Version requirements ===\n" + versions)
    if not all(checks.values()):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
