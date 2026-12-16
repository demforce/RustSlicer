use orca_rust_core::{
    job::{simulation::Simulation, toolpath::Extrusion},
    machine::BAMBU,
    mesh::Mesh,
    models::{Sample, Shape},
    process::{Fill, Plate, Role, Seam},
};
fn wave() -> Mesh {
    Mesh::from_stl(
        &Sample {
            shape: Shape::Wave,
            ..Default::default()
        }
        .stl()
        .unwrap(),
    )
    .unwrap()
}
fn simulate(mesh: &Mesh, plate: &Plate) -> Result<Simulation, String> {
    Simulation::prepare_a1_process(mesh, plate, BAMBU[0].with_cad(true)?)
}
#[test]
fn sandwich_variable_layers_roundtrip() {
    let mesh = wave();
    for &fill in Fill::ALL {
        let p = Plate {
            fill,
            seam: Seam::Staggered,
            skins: 1,
            density: 30.,
            outer_speed: 11.,
            ..Plate::a1_cad()
        };
        let sim = simulate(&mesh, &p).unwrap_or_else(|e| panic!("{fill:?}: {e}"));
        let job = sim
            .exportable()
            .unwrap_or_else(|| panic!("{fill:?}: {:?}", sim.alerts().first()));
        let mut counts = vec![];
        for (i, l) in job.layers().iter().enumerate() {
            let mut roles = vec![];
            for m in l.moves.iter().filter(|m| m.extrude) {
                let (role, v) = m.process.unwrap();
                if role == Role::Wall(0) {
                    assert!(v <= 11.);
                }
                if i == 0 {
                    assert_eq!((m.from_z, m.to_z), (0.2, 0.2));
                }
                roles.push(role);
            }
            counts.push(roles.len());
            roles.dedup();
            let skin = i == 0 || i + 1 == job.layers().len();
            assert_eq!(
                roles[..3],
                p.wall_order(i)
                    .into_iter()
                    .map(Role::Wall)
                    .collect::<Vec<_>>()
            );
            assert!(roles.contains(&if skin { Role::Skin } else { Role::Fill }));
        }
        assert!(counts.windows(2).any(|p| p[0] != p[1]));
        let output = sim
            .export_a1(Extrusion::Spatial)
            .unwrap_or_else(|e| panic!("{fill:?}: {e}"));
        assert!(output.gcode().contains("; ORCA_VARIABLE_PATHS "));
        assert!(output.gcode().contains(" F660\n"));
        let replay = Simulation::replay_a1(&output.three_mf().unwrap()).unwrap();
        assert_eq!(replay.layer_count(), sim.layer_count());
        assert!(replay.alerts().is_empty());
    }
}
#[test]
fn hole_rotation() {
    let mesh = Mesh::from_stl(include_bytes!("../samples/polyhole.stl")).unwrap();
    let plate = Plate {
        polyholes: true,
        twist: true,
        offset: [12., -8.],
        ..Plate::a1_cad()
    };
    let sim = simulate(&mesh, &plate).unwrap();
    let output = sim.export_a1(Extrusion::Projected).unwrap();
    let [x, y, a, b] = output.report().bbox;
    assert!((x + a - 280.).abs() < 1e-4 && (y + b - 240.).abs() < 1e-4);
    Simulation::replay_a1(output.gcode().as_bytes()).unwrap();
}
#[test]
fn invalid_options_never_fall_back() {
    let mesh = wave();
    let p = Plate::a1_cad();
    assert!(Simulation::prepare_a1_process(&mesh, &p, BAMBU[0]).is_err());
    for invalid in [
        Plate::default(),
        Plate {
            temp: 240.,
            ..p.clone()
        },
        Plate {
            scarf: 1.,
            ..p.clone()
        },
        Plate {
            supports: true,
            ..p.clone()
        },
        Plate {
            offset: [200., 0.],
            ..p.clone()
        },
    ] {
        assert!(simulate(&mesh, &invalid).is_err());
    }
    assert!(
        simulate(
            &Mesh::from_stl(include_bytes!("../samples/overhang.stl")).unwrap(),
            &p
        )
        .is_err()
    );
}

#[test]
fn cad_conflict_blocks_both_modes_and_locates_the_actual_layer() {
    let mesh = wave();
    let mut m = BAMBU[0].with_cad(true).unwrap();
    m.head.rod_height = m.head.clearance + 0.12;
    let sim = Simulation::prepare_a1_process(&mesh, &Plate::a1_cad(), m).unwrap();
    assert!(sim.exportable().is_none());
    for mode in [Extrusion::Projected, Extrusion::Spatial] {
        assert!(sim.export_a1(mode).is_err());
    }
    let first = &sim.alerts()[0];
    assert!(sim.steps()[first.step].layer < sim.layer_count() - 1);
    assert!(
        sim.alerts()
            .iter()
            .all(|a| a.obstacle.is_none_or(|o| o < a.step))
    );
    m.head.incidence_deg = 0.1;
    assert!(Simulation::prepare_a1_process(&mesh, &Plate::a1_cad(), m).is_err());
}
#[test]
fn replay_rejects_mismatched_surface_settings_and_outlines_despite_valid_crc() {
    let p = Plate::a1_cad();
    assert!(p.slice(Some(&wave())).is_err());
    let sim = simulate(&wave(), &p).unwrap();
    let out = sim.export_a1(Extrusion::Projected).unwrap();
    let (body, _) = out.gcode().rsplit_once("; ORCA_CRC32 ").unwrap();
    let face = body
        .lines()
        .find(|l| l.starts_with("; ORCA_FACE "))
        .unwrap();
    for (before, after) in [
        (face, "; ORCA_FACE [[0,0,0],[1,0,0],[0,1,0]]"),
        ("; ORCA_OUTLINES ", "; ORCA_OUTLINES 1"),
        ("; wall_loops = 3", "; wall_loops = 8"),
        ("\"temp\":220.", "\"temp\":240."),
    ] {
        let changed = body.replacen(before, after, 1);
        assert!(body != changed);
        let code = format!(
            "{changed}; ORCA_CRC32 {:08X}\n",
            crc32fast::hash(changed.as_bytes())
        );
        assert!(Simulation::replay_a1(code.as_bytes()).is_err());
    }
}
