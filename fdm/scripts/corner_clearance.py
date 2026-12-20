"""Check Rust gap filling on rotated rectangular frames at export precision."""
import argparse
import math
from pathlib import Path
import tempfile

from compare_reference import crosses, parse
from corner_benchmark import export, middle_spans
from fixtures import save, square_faces


def check(inspect, folder, loops, thickness, angle):
    fixture = folder/"rotated.stl"
    sin, cos = math.sin(math.radians(angle)), math.cos(math.radians(angle))

    def rotate(x, y, z):
        x = x-12-thickness+(1.5 if x > 12+thickness else -1.5)
        y = y-12-thickness
        return 10+x*cos-y*sin, 10+x*sin+y*cos, z

    def local(p):
        x, y = p[0]-10, p[1]-10
        return x*cos+y*sin, y*cos-x*sin

    faces = square_faces(10, 14+2*thickness, (10+thickness, 14+thickness))
    save(fixture, [[rotate(*v) for v in face] for face in faces])
    cfg = dict(wall_loops=loops, solid_infill_direction=angle, seam_gap="10%", high_precision_gcode=1,
               top_shell_layers=3, bottom_shell_layers=3, top_shell_thickness=0, bottom_shell_thickness=0,
               sparse_infill_density="20%", minimum_sparse_infill_area=0, gap_fill_target="everywhere")
    text, _ = export(inspect, fixture, folder, cfg, 1, False)
    layers = parse(text, False)
    if len(layers) != 10:
        raise ValueError("Missing layers")
    segments = gaps = 0
    for layer in layers:
        for (a, b), (role, width, _, _) in zip(layer.segments, layer.beads, strict=True):
            if width <= 0 or crosses(local(a), local(b), (-3.5, -2, 3.5, 2)):
                raise ValueError(f"{role} on layer Z={layer.z} has invalid width or enters the bore")
            segments += 1
            gaps += role == "Gap infill"
    return segments, gaps


def run(inspect, middle=False):
    cases = segments = gaps = 0
    with tempfile.TemporaryDirectory(dir="fixtures") as tmp:
        folder = Path(tmp).resolve()
        for loops in (1, 2, 3):
            spans = middle_spans(loops) if middle else (
                i*.01 + (loops-2)*.71416 for i in [190, 200, 210, 220, 235, 245, 250])
            for t in spans:
                for angle in (0, 15, 30, 45, 75, 90):
                    try:
                        count, gap_count = check(inspect, folder, loops, t, angle)
                    except ValueError as exc:
                        raise ValueError(f"{loops} walls, {t:.5f} mm, {angle} degrees") from exc
                    cases += 1
                    segments += count
                    gaps += gap_count
    if not gaps:
        raise ValueError("Missing gap infill")
    print(f"{cases} frames, {segments} extrusion segments including {gaps} gap segments, all clear of the bore")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--inspect", type=Path, default=Path("target/release/examples/inspect"))
    parser.add_argument("--middle", action="store_true", help="check the split middle bead and adjacent spans")
    args = parser.parse_args()
    run(args.inspect, args.middle)
