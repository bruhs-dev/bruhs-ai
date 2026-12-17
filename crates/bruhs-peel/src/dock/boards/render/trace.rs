use super::*;
use std::time::Instant;

#[test]
#[ignore = "local wall-clock measurement"]
fn board_display_list_cost() {
    for count in [1_000, 10_000] {
        for repeat in 1..=3 {
            let editor = board::BoardEditor::new(board::benchmark_scene(count).unwrap()).unwrap();
            let mut input = BoardInput::new(editor);
            let images = BTreeMap::new();
            let mut projection = Projection::default();
            for phase in ["pan", "one", "all"] {
                let mut samples = Vec::new();
                let mut items = 0;
                for step in 0..180 {
                    let t = f64::from(step) / 179.;
                    if phase == "pan" {
                        input.editor.camera.x = 400. * t;
                        input.editor.camera.y = 200. * t;
                    } else {
                        if step == 0 {
                            let editor = &mut input.editor;
                            editor.camera = board::Camera::default();
                            editor.selection = if phase == "one" {
                                std::collections::BTreeSet::from(["node-00000".into()])
                            } else {
                                editor.document().shapes.keys().cloned().collect()
                            };
                            editor.start_move();
                        }
                        input
                            .editor
                            .preview_move(Point::new(180. * t, 90. * t))
                            .unwrap();
                        if step == 179 {
                            input.editor.commit_move(1).unwrap();
                        }
                    }
                    let start = Instant::now();
                    let frame = projection.drawing(&input, &images, 1280., 800.);
                    samples.push(start.elapsed().as_nanos());
                    items += std::hint::black_box(frame).items.len();
                }
                samples.sort_unstable();
                println!(
                    "board_cost {count} {repeat} {phase} {items} p95_ns={} max_ns={}",
                    samples[170], samples[179]
                );
            }
        }
    }
}
