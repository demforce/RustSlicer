"""Small offline regression cases. Run with python3 -m unittest discover -s scripts."""
import csv
import tempfile
import unittest
from pathlib import Path

from a1_compare import AREA, COMMON, VERSION, measure, studio_blocks
from a1_motion import audit, deviations
from a1_profiles import resolve, save


class A1(unittest.TestCase):
    def test_inheritance_includes_and_cycles(self):
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            save(root / "base.json", dict(name="base", n=1, k=5))
            save(root / "script.json", dict(name="script", machine_start_gcode="macro"))
            save(root / "model.json", dict(name="model", n=2, inherits="base", include=["script"]))
            sources = {}
            self.assertEqual(resolve(root, "model", sources),
                             dict(name="model", n=2, k=5, machine_start_gcode="macro"))
            self.assertEqual(len(sources), 3)
            save(root / "base.json", dict(name="base", inherits="model"))
            with self.assertRaises(ValueError):
                resolve(root, "model", {})

    def test_only_rendered_sequences(self):
        params = "".join(f"; {k} = {v}\n" for k, v in COMMON.items())
        code = (f"; BambuStudio {VERSION}\n; CONFIG_BLOCK_START\n{params}; CONFIG_BLOCK_END\n"
                "; EXECUTABLE_BLOCK_START\nM73 P0 R7\nG28\n; MACHINE_START_GCODE_END\n"
                "G90\nG21\nM83 ; relative\n; CHANGE_LAYER\nM981 S0 P20000\n"
                "; MACHINE_END_GCODE_START\nM104 S0\nM140 S0\n; EXECUTABLE_BLOCK_END\n")
        self.assertNotIn("M73 P", studio_blocks(code)[2])
        for bad in (code.replace("G28", "G28\nM104 S{temp}"),
                    code.replace("M83", "M82"), code.replace("M140 S0", ""),
                    code.replace("wall_loops = 1", "wall_loops = 2")):
            with self.assertRaises(ValueError):
                studio_blocks(bad)

    def test_excludes_prime_wipe_and_optional_motion(self):
        model = ("; CHANGE_LAYER\nG1 X1 Y2 Z0.2 F600\nG1 E-0.8\nG1 E0.8\n"
                 "G1 X4 E0.1\nG1 X3 E-0.8\n; SKIPPABLE_START\nG1 X22 E1\n; SKIPPABLE_END\n")
        report = measure(model, candidate=True)
        self.assertAlmostEqual(report["volume_mm3"], AREA*0.1)
        self.assertEqual(report["layers"][0]["bounds"], [1., 2., 4., 2.])
        for bad in (model.replace("G1 E0.8", ""), model.replace("X4", "X4 Z1"),
                    model.replace("X4", "X4\nM82\nG1 X3")):
            with self.assertRaises(ValueError):
                measure(bad, candidate=True)

    def test_simultaneous_xyz_and_trace(self):
        machine = dict(printer_model="Bambu Lab A1", nozzle_diameter=["0.4"],
                       nozzle_height="4.76", extruder_clearance_max_radius="73",
                       extruder_clearance_height_to_rod="25", printable_height="256",
                       machine_max_speed_x=["500"], machine_max_speed_y=["500"],
                       machine_max_speed_z=["30"], machine_max_speed_e=["30"])
        filament = {"filament_max_volumetric_speed": ["21"]}
        # Synthetic 3-4-12 triangle at 13 mm/s. Each axis component is known.
        code = "; SIMULATION ONLY - NOT FOR PRINTERS\nG21\nG90\nM83\nG1 X3 Y4 Z12 E0.1 F780\n"
        report, segments = audit(code, machine, filament)
        self.assertEqual(report["all_three_axes"], 1)
        self.assertEqual(report["max_mm_s"], dict(X=3., Y=4., Z=12., E=0.1))
        self.assertFalse(report["firmware_verified"])
        rows = csv.DictReader(["line,x,y,z", "5,1.5,2,6", "5,3.8,3.4,12"])
        self.assertAlmostEqual(deviations(rows, segments)["max_mm"], 1.)
        with self.assertRaisesRegex(ValueError, "Velocità Z"):
            audit(code.replace("F780", "F2340"), machine, filament)
        with self.assertRaisesRegex(ValueError, "Portata"):
            audit(code.replace("E0.1", "E10"), machine, filament)
