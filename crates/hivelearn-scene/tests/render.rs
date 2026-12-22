//! La escena entera en una GPU real. Sin adaptador gráfico (algunas máquinas de CI) la prueba se salta.
use std::sync::Arc;
use std::time::{Duration, Instant};

use hivelearn_game::game::world::GameWorld;
use hivelearn_render::render::camera::Camera;
use hivelearn_render::render::models::{ModelId, Models};
use hivelearn_render::render::scene::{Actor, Clip, SceneFrame};
use hivelearn_render::render::xform::scale;
use hivelearn_scene::{Gpu, Image, Scene};

const DT: f32 = 1.0 / 60.0;

fn bee(models: &Models, still: bool) -> SceneFrame {
    let s = models.get(ModelId::Honeybee).unwrap().scale_for_height(5.0);
    SceneFrame {
        actors: vec![Actor {
            model: ModelId::Honeybee,
            xf: scale([s, s, s]),
            tint: [1.0; 3],
            emissive: ([0.0; 3], 0.0),
            clip: Clip::Fly,
        }],
        still,
        ..Default::default()
    }
}

/// Píxeles que cambian claramente entre dos imágenes.
fn changed(a: &Image, b: &Image) -> usize {
    a.rgba
        .chunks_exact(4)
        .zip(b.rgba.chunks_exact(4))
        .filter(|(a, b)| a.iter().zip(*b).any(|(x, y)| x.abs_diff(*y) > 12))
        .count()
}

// Una sola prueba: Bevy solo admite un registro global por proceso y así se crea una sola escena.
#[test]
fn the_scene_draws_animates_and_resizes() {
    let gpu = match Gpu::own() {
        Ok(gpu) => gpu,
        Err(e) => {
            eprintln!("prueba saltada: {e}");
            return;
        }
    };
    let models = Arc::new(Models::load());
    let mut scene = Scene::new(gpu, models.clone(), (320, 180)).unwrap();
    let camera = Camera::default();
    let mut t = 0.0;
    let mut run = |scene: &mut Scene, frame: &SceneFrame, n: usize| {
        for _ in 0..n {
            t += DT;
            scene.render(frame, &camera, t, 1.0, true);
        }
        scene.read().unwrap()
    };

    let empty = run(&mut scene, &SceneFrame::default(), 3);
    let first = run(&mut scene, &bee(&models, false), 4);
    assert!(changed(&empty, &first) > 500, "la abeja se ve");
    let later = run(&mut scene, &bee(&models, false), 5);
    assert!(changed(&first, &later) > 20, "la abeja aletea");

    let frozen = run(&mut scene, &bee(&models, true), 2);
    let same = run(&mut scene, &bee(&models, true), 10);
    assert_eq!(
        changed(&frozen, &same),
        0,
        "sin movimiento, se queda quieta"
    );

    let gone = run(&mut scene, &SceneFrame::default(), 2);
    assert_eq!(changed(&empty, &gone), 0, "el personaje se retira");

    // La portada del juego, tras cambiar de tamaño.
    scene.resize((400, 200));
    let game = GameWorld::default();
    let home = run(&mut scene, &game.frame(&models), 4);
    assert_eq!((home.width, home.height), (400, 200));
    let bright = home.rgba.chunks_exact(4).filter(|p| p[1] > 90).count();
    assert!(bright > 500, "la portada tiene luz: {bright}");

    // La copia sin esperas llega igual que la directa.
    scene.request_copy();
    let start = Instant::now();
    let copy = loop {
        if let Some(c) = scene.take_copy() {
            break c;
        }
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "la copia no llega"
        );
        std::thread::sleep(Duration::from_millis(1));
    };
    assert_eq!(copy, home);
}
