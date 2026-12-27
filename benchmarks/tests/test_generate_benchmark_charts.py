import importlib.util
from pathlib import Path
import tempfile
import unittest
import xml.etree.ElementTree as ET


ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("benchmark_charts", ROOT / "scripts/generate-benchmark-charts.py")
charts = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(charts)


class ChartTests(unittest.TestCase):
    def test_missing_values_are_omitted_but_zero_is_retained(self):
        rows = [
            {"version": "Missing", "measurement_class": "historical", "rss_mib": ""},
            {"version": "Zero & <test>", "measurement_class": "controlled", "rss_mib": "0"},
        ]
        svg = charts.render(rows, "rss_mib", "Memory", "MiB", False, "Device")
        ET.fromstring(svg)
        self.assertNotIn("Missing</text>", svg)
        self.assertIn("Zero &amp; &lt;test&gt;", svg)
        self.assertIn("#087c70", svg)

    def test_invalid_numeric_and_class_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "input.csv"
            for value, kind in (("nan", "historical"), ("-1", "historical"), ("1", "unknown")):
                path.write_text(f"version,measurement_class,rss_mib\nA,{kind},{value}\n", encoding="utf-8")
                with self.assertRaises(ValueError):
                    charts.read_rows(path)

    def test_all_device_data_and_generated_svgs(self):
        for device in (ROOT / "benchmarks/rocknix").iterdir():
            if not device.is_dir():
                continue
            for filename, source, field, title, unit, log in charts.CHARTS:
                rows = charts.read_rows(device / source)
                svg = charts.render(rows, field, title, unit, log, device.name.upper())
                ET.fromstring(svg)
                self.assertEqual(svg, (ROOT / "benchmarks/charts" / device.name / filename).read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
