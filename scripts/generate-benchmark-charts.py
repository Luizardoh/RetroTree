#!/usr/bin/env python3
"""Generate development-only SVG charts from the device benchmark CSV files."""

import argparse
import csv
import math
from pathlib import Path
from xml.sax.saxutils import escape


ROOT = Path(__file__).resolve().parents[1]
CHARTS = (
    ("memory.svg", "performance.csv", "rss_mib", "Resident memory", "MiB", False),
    ("memory-peak.svg", "performance.csv", "peak_rss_mib", "Peak resident memory", "MiB", False),
    ("cache-size.svg", "performance.csv", "cache_mib", "Cache size", "MiB", False),
    ("cache-load.svg", "startup-tests.csv", "cache_load_ms", "Cache load time", "ms", False),
    ("startup.svg", "startup-tests.csv", "first_map_ms", "Time to first map", "ms", False),
    ("smart-performance.svg", "smart-tests.csv", "trace_duration_ms", "Smart trace duration", "ms", True),
    ("smart-checks.svg", "smart-tests.csv", "checks", "Smart checks", "checks", False),
)
NUMERIC_FIELDS = {
    "indexed_nodes", "rss_mib", "peak_rss_mib", "swap_mib", "threads", "cache_mib",
    "base_index_bytes", "journal_bytes", "journal_records", "cache_load_ms", "first_map_ms",
    "reopen_min_ms", "reopen_max_ms", "full_scan_ms", "incremental_ms", "checks",
    "directories_checked", "trace_duration_ms", "wall_time_ms",
}


def read_rows(path):
    with path.open(encoding="utf-8-sig", newline="") as stream:
        reader = csv.DictReader(stream)
        if not reader.fieldnames or not {"version", "measurement_class"} <= set(reader.fieldnames):
            raise ValueError(f"{path}: missing version or measurement_class")
        rows = list(reader)
    for number, row in enumerate(rows, 2):
        if None in row or any(value is None for value in row.values()):
            raise ValueError(f"{path}:{number}: incorrect column count")
        if row["measurement_class"] not in {"historical", "controlled"}:
            raise ValueError(f"{path}:{number}: invalid measurement class")
        for field in NUMERIC_FIELDS & row.keys():
            if row[field] and (not math.isfinite(float(row[field])) or float(row[field]) < 0):
                raise ValueError(f"{path}:{number}: invalid {field}")
    return rows


def label(row):
    parts = [row["version"]]
    if row.get("scenario"):
        parts.append(row["scenario"])
    elif row.get("scan_mode"):
        parts.append(row["scan_mode"])
    return " · ".join(parts)


def nice_max(value):
    if value <= 0:
        return 1
    power = 10 ** math.floor(math.log10(value))
    return next(n * power for n in (1, 2, 5, 10) if n * power >= value)


def number(value):
    return f"{value:,.2f}".rstrip("0").rstrip(".") if value % 1 else f"{value:,.0f}"


def render(rows, field, title, unit, logarithmic, device):
    if any(field not in row for row in rows):
        raise ValueError(f"Missing metric column: {field}")
    points = [(label(row), float(row[field]), row["measurement_class"]) for row in rows if row[field]]
    width, left, plot, top, step = 1000, 380, 455, 100, 38
    height = max(190, top + step * len(points) + 65)
    maximum = max((p[1] for p in points), default=0)
    if logarithmic:
        ticks = [0, 1, 10, 100, 1000, 10000, 100000]
        while ticks[-1] < maximum:
            ticks.append(ticks[-1] * 10)
        ticks = [v for v in ticks if v <= maximum] + [next((v for v in ticks if v >= maximum), ticks[-1])]
        ticks = sorted(set(ticks))
        limit = max(ticks[-1], 1)
        position = lambda v: plot * math.log1p(v) / math.log1p(limit)
    else:
        limit = nice_max(maximum)
        ticks = [limit * i / 5 for i in range(6)]
        position = lambda v: plot * v / limit
    esc = lambda s: escape(str(s), {'"': "&quot;"})
    out = [f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" role="img">',
           f'<title>{esc(title)} — {esc(device)}</title>',
           '<desc>Bars show recorded measurements only. Blue denotes historical observations; teal denotes controlled benchmarks.</desc>',
           '<rect width="100%" height="100%" rx="10" fill="#ffffff"/>',
           '<g font-family="Arial, sans-serif" fill="#17263b">',
           f'<text x="24" y="35" font-size="23" font-weight="bold">{esc(title)} · {esc(device)}</text>',
           f'<text x="24" y="61" font-size="14" fill="#45566c">{esc(unit)} · {"log(1 + value) scale" if logarithmic else "linear scale"} · Missing values omitted</text>']
    bottom = top + max(1, len(points)) * step
    for tick in ticks:
        x = left + position(tick)
        out.extend([f'<path d="M{x:.2f} {top - 8} V{bottom}" stroke="#d8e0ea"/>',
                    f'<text x="{x:.2f}" y="{bottom + 19}" text-anchor="middle" font-size="11" fill="#45566c">{esc(number(tick))}</text>'])
    for i, (name, value, kind) in enumerate(points):
        y = top + i * step
        color = "#2864b4" if kind == "historical" else "#087c70"
        length = position(value)
        out.extend([f'<text x="24" y="{y + 17}" font-size="14">{esc(name)}</text>',
                    f'<rect x="{left}" y="{y}" width="{max(length, 2):.2f}" height="23" rx="3" fill="{color}"/>',
                    f'<text x="{left + length + 8:.2f}" y="{y + 17}" font-size="13" font-weight="bold">{esc(number(value))}</text>'])
    if not points:
        out.append('<text x="24" y="117" font-size="14">No measurements recorded.</text>')
    out.extend([f'<rect x="24" y="{height - 26}" width="12" height="12" rx="2" fill="#2864b4"/>',
                f'<text x="42" y="{height - 16}" font-size="12">Historical observation</text>',
                f'<rect x="205" y="{height - 26}" width="12" height="12" rx="2" fill="#087c70"/>',
                f'<text x="223" y="{height - 16}" font-size="12">Controlled benchmark</text>', '</g></svg>'])
    return "\n".join(out) + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="verify generated SVGs without writing")
    args = parser.parse_args()
    devices = sorted(p for p in (ROOT / "benchmarks/rocknix").iterdir() if p.is_dir())
    if not devices:
        parser.error("No device data directories found")
    stale = []
    for device in devices:
        data = {name: read_rows(device / name) for name in {chart[1] for chart in CHARTS}}
        for filename, source, field, title, unit, logarithmic in CHARTS:
            output = ROOT / "benchmarks/charts" / device.name / filename
            svg = render(data[source], field, title, unit, logarithmic, device.name.upper())
            if args.check:
                if not output.exists() or output.read_text(encoding="utf-8") != svg:
                    stale.append(str(output.relative_to(ROOT)))
            else:
                output.parent.mkdir(parents=True, exist_ok=True)
                output.write_text(svg, encoding="utf-8", newline="\n")
    if stale:
        parser.exit(1, "Stale or missing charts:\n" + "\n".join(stale) + "\n")


if __name__ == "__main__":
    main()
