"""Use synthetic readings to verify the offline worksheet calculator."""
from io import StringIO
from pathlib import Path
import sys
import unittest

CALIBRATION = Path(__file__).resolve().parents[1] / "calibration"
sys.path.insert(0, str(CALIBRATION))
from analizza import NOMINAL, analyze


def sample():
    rows = ["quota;nominale_mm;lettura_1_mm;lettura_2_mm;lettura_3_mm"]
    for key, n in NOMINAL.items():
        p = n - 0.1 if key == "Foro X" else n
        rows.append(f"{key};{n};{p};{p+0.02};{p-0.02}".replace(".", ","))
    return "\n".join(rows)


class Measurements(unittest.TestCase):
    def test_signed_deviation_and_repeatability(self):
        rows, delta = analyze(StringIO(sample()))
        self.assertAlmostEqual(rows["Foro X"][1], -0.1)
        self.assertAlmostEqual(rows["X"][2], 0.04)
        self.assertAlmostEqual(delta, 0.1)

    def test_empty_template_is_not_a_measurement(self):
        with (CALIBRATION / "misure.csv").open() as stream:
            with self.assertRaisesRegex(ValueError, "Lettura mancante"):
                analyze(stream)

    def test_invalid_or_mixed_rows_are_rejected(self):
        data = sample()
        for bad in [data.replace("Foro X", "Foro Y"), data.rsplit("\n", 1)[0],
                    data.replace("9,9", "NaN"), data.replace("X;40,0;", "X;41,0;")]:
            with self.subTest(data=bad), self.assertRaises(ValueError):
                analyze(StringIO(bad))
