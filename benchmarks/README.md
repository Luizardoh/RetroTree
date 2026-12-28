# Performance history

This directory preserves RetroTree Analyzer performance observations and reproducible benchmark results. CSV files are the source of truth for the device charts. Existing Windows benchmark files remain in their original locations.

## XF40H

The [device notes](rocknix/xf40h/hardware.md) describe the available hardware information and provenance. The [performance](rocknix/xf40h/performance.csv), [startup](rocknix/xf40h/startup-tests.csv), and [Smart](rocknix/xf40h/smart-tests.csv) CSVs contain the recorded values.

The [Alpha 6.5 segmented-cache observation](rocknix/xf40h/cache-segments.csv) records approximate physical sizes and segment count. Integrity and completeness remain under investigation, so these values are excluded from performance comparison charts.

| Metric | Generated chart |
| --- | --- |
| Resident memory | [memory.svg](charts/xf40h/memory.svg) |
| Peak resident memory | [memory-peak.svg](charts/xf40h/memory-peak.svg) |
| Cache size | [cache-size.svg](charts/xf40h/cache-size.svg) |
| Cache load time | [cache-load.svg](charts/xf40h/cache-load.svg) |
| Time to first map | [startup.svg](charts/xf40h/startup.svg) |
| Smart accumulated trace time | [smart-performance.svg](charts/xf40h/smart-performance.svg) |
| Smart checks | [smart-checks.svg](charts/xf40h/smart-checks.svg) |

## Methodology and limitations

**Historical observations** are development reports with potentially different workloads, firmware, timing boundaries, and measurement methods. They provide context and do not establish controlled regressions or improvements. **Controlled benchmarks** use documented, repeatable conditions and comparable workloads. Record the method, sample count, and aggregation in the notes or a linked report.

Memory is in MiB (1 MiB = 1,024 KiB). Linux `/proc` values reported as kB are treated as KiB. The original readings are preserved in notes where available. Cache sizes reported approximately remain approximate. A blank cell means unknown or unmeasured. Zero denotes an observed zero.

Startup metrics have separate boundaries. Cache load measures cache reading, `first_map_ms` measures interface appearance to map presentation in the current historical data, and the earlier Tools reopening range measures a different interval. The initial scan exceeded 99 seconds without a recorded completion time. No completion value is plotted for it. The Alpha 6 first-map value is approximate and was reported for both Smart and Manual.

Smart trace durations are accumulated trace measurements and may differ from elapsed wall time. A check count is not necessarily a count of distinct directories. The trace chart uses a labeled log(1 + value) scale to show both short and long observations. Other charts use linear scales. Missing values are omitted and are never interpolated. Historical data across modes and versions should not be treated as a controlled comparison.

The existing Windows results remain in place, including [phase 2](phase2-windows.md), [phase 3](phase3-windows.md), [streaming and memory analysis](phase3-optimization.md), [phase 4](phase4-windows.md), [phase 4.1](phase41-windows.md), [localized phase 5 measurements](phase5-local-windows.md), and [phase 5.2 memory CSV](phase52-memory-windows.csv). The [Windows summary](windows/historical-summary.csv) captures selected values previously available only in prose. Original reports describe fixtures, units, and limitations. Windows results are not mixed into device charts. Controlled fixture workloads do not imply controlled OS cache or host load.

## Add a measurement

1. Verify units, timing boundaries, device, firmware, filesystem, scan mode, and workload. Record the measurement date and commit when known. Leave unknown fields empty.
2. Append a row to the appropriate CSV. Use `historical` or `controlled` for `measurement_class`. Preserve original observations and note approximations, conditions, and source. Correct earlier rows only when an error is verifiable.
3. For a new device or a separate controlled environment, create a distinct directory under `benchmarks/rocknix/` with the three CSVs and hardware notes. Keep firmware and filesystem cohorts separate. Add equivalent platform support to the generator if needed.
4. Regenerate and check the charts, then review the data and document any limitations. Report possible trends without attributing unverified causes.

## Regenerate

Run from the repository root with Python 3.10 or newer. No third-party packages are required.

```sh
python scripts/generate-benchmark-charts.py
python scripts/generate-benchmark-charts.py --check
python -m unittest discover -s benchmarks/tests
```

The generator validates numeric fields and writes deterministic SVGs under `benchmarks/charts/<device>/`. `--check` exits with an error if any expected chart is missing or stale. The script is development-only and adds no runtime dependencies to Analyzer or Manager.
