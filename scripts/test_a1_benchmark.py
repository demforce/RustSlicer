import unittest
import zlib

from a1_benchmark import AREA, compare_sequences, metrics, rust_blocks

PARAMS = {f'machine_max_{k}_{axis}': v for axis in 'xyze'
          for k, v in [('speed', '30,10'), ('acceleration', '1500')]}
PARAMS.update(filament_flow_ratio='0.98', retraction_length='0.8', filament_max_volumetric_speed='21')
FIRST = """; CHANGE_LAYER
M73 L1
M991 S0 P0
M204 S500
G1 E-0.8 F1800
G1 X158 Y2 Z0.2 F600
G1 E0.8
"""
END = "G1 E-0.8 F1800\n"


class Benchmark(unittest.TestCase):
    def test_relative_e_on_slope_and_diagonal(self):
        for mode, length in [('XY', 5.), ('XYZ', (25.04)**0.5)]:
            k = 0.4*0.2*0.98/AREA
            body = FIRST + f"""; ORCA_HEIGHT 0.2
G1 X161 Y6 E{5*k}
; CHANGE_LAYER
M73 L2
M991 S0 P1
; ORCA_HEIGHT 0.2
G1 X158 Y2 Z0.4 E{length*k}
""" + END
            m = metrics(body, PARAMS, mode)
            self.assertEqual((m['combined'], m['diagonal_xyz']), (1, 1))
            self.assertAlmostEqual(m['volume_mm3'], (5+length)*k*AREA)
            self.assertAlmostEqual(m['peak_deposit_z_mm_s'], 2/(25.04**0.5))
            for bad in [body.replace('F600', 'F6000'), body.replace('S500', 'S2000'),
                        body.replace('M73 L2', 'M73 L3'), body.replace('E0.8', 'E0.7'),
                        body.replace('G1 X161', 'G91\nG1 X161'), body.replace('Z0.4', 'Z300'),
                        body.replace('HEIGHT 0.2', 'HEIGHT 0.23'), body.removesuffix(END)]:
                with self.assertRaises(ValueError):
                    metrics(bad, PARAMS, mode)

    def test_optional_motion_wipe_and_recovery(self):
        block = FIRST + """G1 X159 E0.2
G1 X158 E-.76
G1 E-.04
; SKIPPABLE_START
; SKIPTYPE: timelapse
G1 X220 E5
; SKIPPABLE_END
G3 Z0.6 I1 J0 P1 F42000
"""
        report = metrics(block, PARAMS)
        self.assertAlmostEqual(report['volume_mm3'], 0.2*AREA)
        self.assertAlmostEqual(report['retracted_mm'], 1.6)
        self.assertEqual(report['retractions'], 2)
        self.assertEqual(report['optional']['timelapse'], 1)
        self.assertEqual(report['last_xyz'], (158., 2., 0.6))
        with self.assertRaises(ValueError):
            metrics(block.replace('; SKIPPABLE_END', ''), PARAMS)

    def test_split_retractions_with_rounded_e(self):
        block = FIRST + "G1 X159 E0.2\nG1 X158 E-.75998\nG1 E-.04\nG1 E.8\nG1 X159 E0.2\n" + END
        self.assertEqual(metrics(block, PARAMS)['retractions'], 3)

    def test_only_top_dependent_differences_allowed(self):
        start = 'G28\nM83\n'
        end = 'G1 Z2.4 F900\nG1 Z102 F600\nG1 Z100\nM104 S0\n'
        candidate = end.replace('Z2.4', 'Z2.39').replace('Z102', 'Z101.99').replace('Z100', 'Z99.99')
        self.assertEqual(len(compare_sequences((start, end), (start, candidate), 2., 1.99)), 3)
        for bad in [('', candidate), (start, end), (start, end.replace('S0', 'S220')),
                    (start, candidate.replace('F900', 'F901')), (start, 'G1 Z1.1 F900\nM104 S0')]:
            with self.assertRaises(ValueError):
                compare_sequences((start, end), bad, 2., 1.99)

    def test_crc_and_mode(self):
        body = (b'; CONFIG_BLOCK_START\n; CONFIG_BLOCK_END\n\n; EXECUTABLE_BLOCK_START\nG28\n'
                b'; ORCA_RUST_A1_MODEL_BEGIN v2\n; VOLUME_MODEL XY\n; ORCA_RUST_A1_MODEL_END\n'
                b'M104 S0\nM73 P100 R0\n; EXECUTABLE_BLOCK_END\n')
        data = body + f'; ORCA_CRC32 {zlib.crc32(body):08X}\n'.encode()
        self.assertEqual(rust_blocks(data, 'XY')[1], 'G28\n')
        with self.assertRaises(ValueError):
            rust_blocks(data, 'XYZ')
        with self.assertRaises(ValueError):
            rust_blocks(data.replace(b'G28', b'G29'), 'XY')

    def test_comparison_requires_matching_conditional_branches(self):
        from a1_benchmark import compare_firmware
        stages = [['early'], ['early'], ['third'], ['late']]
        compare_firmware(stages + [['late']]*6, stages + [['late']]*4)
        for i in range(5):
            bad = stages + [['late']]
            bad[i] = ['changed']
            with self.assertRaises(ValueError):
                compare_firmware(stages, bad)

    def test_first_wall_does_not_scale_solid_infill(self):
        from math import pi
        wall = (0.2 * 0.2 + pi * 0.1**2) * 0.98 / AREA
        fill = 0.4 * 0.2 * 0.98 / AREA
        body = '; ORCA_FIRST_WALLS 1\n' + FIRST + (
            f'; ORCA_HEIGHT 0.2\nG1 X159 E{wall}\n; ORCA_HEIGHT 0.2\nG1 X160 E{fill}\n' + END)
        self.assertAlmostEqual(metrics(body, PARAMS, 'XY')['volume_mm3'], (wall + fill) * AREA)
        with self.assertRaises(ValueError):
            metrics(body.replace('WALLS 1', 'WALLS 2'), PARAMS, 'XY')

class ServicePaths(unittest.TestCase):
    def setUp(self):
        from a1_benchmark import ROOT, commands
        self.blocks = [commands((ROOT/'profiles/a1'/f'{name}.txt').read_text()
                       .replace('@CY@', '128').replace('@LIFT@', '1.2'))
                       for name in ('early', 'third', 'late')]
        self.resume = ['G90', 'M83', 'M204 S1500', 'G1 Z1.200000 F600',
                       'G1 X122.200000 Y122.200000 F6000']

    def check(self, ops, layer, resume=None):
        from a1_branches import audit
        return audit(ops, resume or self.resume, (122.2, 122.2, 1.2), layer, 0.8)

    def test_branches(self):
        for layer, ops in zip([1, 3, 4], self.blocks):
            rows = self.check(ops, layer)
            self.assertEqual(len(set(r['flags'] for r in rows)), 16)
            self.assertEqual(sum(r['camera'] for r in rows), 8)
            self.assertEqual(sum(r['g39'] for r in rows), 8 if layer == 3 else 0)
            self.assertEqual(sum(r['g39_3'] for r in rows), 2 if layer == 4 else 0)
        occupied = self.blocks[-1]
        cut = occupied.index('M622.1 S0')
        rows = self.check(occupied[:cut] + occupied[-2:], 4)
        self.assertFalse(any(r['g39_3'] for r in rows))

    def test_bad_paths(self):
        late = self.blocks[-1]
        for op in [late[:-1], late + ['M623'], late[:4]+['G1 E2']+late[4:],
                   late[:4]+['G1 Z0.2']+late[4:], late[:4]+['M82']+late[4:],
                   late[:1]+late[2:], self.blocks[1]]:
            with self.assertRaises(ValueError):
                self.check(op, 4)
        for bad in [self.resume[:-1], self.resume[::-1], self.resume[:-1]+['G1 X1 Y2 F6000']]:
            with self.assertRaises(ValueError):
                self.check(late, 4, bad)
