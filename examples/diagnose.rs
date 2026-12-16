//! Compare raw mesh slices, geometric offsets and planned toolpaths.
use orca_rust_core::{geometry as g, job::Job, profile::Profile, scene::Scene, slice};
fn main() -> Result<(), String> {
    let path = std::env::args_os().nth(1).ok_or("STL oppure 3MF")?;
    let mesh =
        Scene::read(&std::fs::read(path).map_err(|e| e.to_string())?, "Diagnosi")?.merged()?;
    let p = Profile::default();
    let mut s = p.settings();
    s.position = mesh.centered_offset([s.volume.x, s.volume.y]);
    let job = Job::with_profile(&mesh, s, p)?;
    let layers = slice::contours(&mesh, s.volume, s.position, s.height)?;
    println!(
        "layer,z,mesh_x,mesh_y,offset_x,offset_y,planned_x,planned_y,mesh_islands,mesh_holes,omitted,max_omitted_span,bead_mm3"
    );
    for (i, (l, layer)) in layers.iter().zip(job.layers()).enumerate() {
        let area = g::normalize(&l.contours);
        let extent = |a: &g::Shapes| {
            let [lo, hi] = g::bounds(a);
            [hi[0] - lo[0], hi[1] - lo[1]]
        };
        let [x, y] = extent(&area);
        let [u, v] = extent(&g::inset(&area, s.width / 2.));
        let [a, b] = extent(&vec![vec![
            layer
                .moves
                .iter()
                .filter(|m| m.contour)
                .flat_map(|m| [m.from, m.to])
                .collect(),
        ]]);
        let holes: usize = area.iter().map(|r| r.len() - 1).sum();
        let volume: f64 = layer
            .moves
            .iter()
            .map(|m| m.width * m.length() * layer.thickness)
            .sum();
        let missing = layer
            .omitted_bounds
            .iter()
            .map(|[a, b]| g::distance(*a, *b))
            .fold(0., f64::max);
        println!(
            "{},{:.3},{x},{y},{u},{v},{a},{b},{},{holes},{},{missing},{volume}",
            i + 1,
            layer.z,
            area.len(),
            layer.omitted
        );
    }
    Ok(())
}
