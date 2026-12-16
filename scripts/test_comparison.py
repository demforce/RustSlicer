"""Regression cases for both Orca G-code dialects used by the comparison."""
import math
import pathlib
import tempfile
import unittest

from compare_reference import arc, compare, layers, extent
from coupon import coupon
from fixtures import save
from verify_a1 import MODEL

LAYER = """M83
; CHANGE_LAYER
; Z_HEIGHT: 0.2
G1 X1 Y2
; FEATURE: Outer wall
G1 X3 E.2
G1 Y4 E.1
"""


class Comparison(unittest.TestCase):
    def test_coupon_is_reproducible(self):
        with tempfile.TemporaryDirectory() as d:
            target = pathlib.Path(d) / "sample.stl"
            save(target, coupon())
            self.assertEqual(MODEL.read_bytes(), target.read_bytes())

    def test_repeated_feature_across_layers(self):
        code = LAYER + "; CHANGE_LAYER\n; Z_HEIGHT: 0.4\nG1 X1 Y2\nG1 X3 Y4 E.1"
        self.assertEqual([extent(p) for _, p in layers(code)], [(2, 2), (2, 2)])

    def test_axes_are_modal(self):
        self.assertEqual(extent(next(layers(LAYER))[1]), (2, 2))

    def test_absolute_retraction_and_reset(self):
        code = LAYER.replace("M83", "M82") + "G92 E0\nG1 X6 E.5\nG1 X22 E.4"
        self.assertEqual(extent(next(layers(code))[1]), (5, 2))

    def test_repeated_outer_wall_after_wipe(self):
        code = LAYER + "; WIPE_START\nG1 X35 E-.1\n; WIPE_END\nG1 X5 Y2\nG1 Y9 E.2"
        self.assertEqual(extent(next(layers(code))[1]), (4, 7))

    def test_arc_directions_and_radius(self):
        for clockwise in (True, False):
            points = list(arc((5, 0), (-5, 0), {"I":-5}, clockwise))
            self.assertTrue(all(abs(math.hypot(*p)-5)<1e-6 for p in points))
            self.assertEqual(points[0][1] < 0, clockwise)
            self.assertEqual(points[-1], (-5, 0))

    def test_arc_motion_is_included(self):
        line = LAYER + "G2 X3 Y8 I0 J2 E.4"
        self.assertEqual(extent(next(layers(line))[1]), (2, 6))

    def test_different_z_is_an_error(self):
        with self.assertRaises(ValueError):
            compare(LAYER, LAYER.replace("0.2", "0.3"))

    def test_later_layer_changes_detected(self):
        self.assertEqual(compare(LAYER+LAYER, LAYER+LAYER.replace("X3", "X4")), [0.,1.])

    def test_missing_contour_is_an_error(self):
        with self.assertRaises(ValueError):
            compare(LAYER, LAYER.replace("Outer", "Inner"))

    def test_empty_is_not_success(self):
        with self.assertRaises(ValueError):
            compare("", "")
