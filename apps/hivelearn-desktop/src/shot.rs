//! Captura de la escena 3D sin ventana: `--shot salida.png [--overview] [--at celda] [--burst] [--low] [--home]
//! [--run] [--size 1280x720] [--frames n] [--bench]`. Usa la GPU real; falla con un mensaje si no hay adaptador.

use crate::game::{layout::build_world, world::GameWorld};
use hivelearn_render::render::models::Models;
use hivelearn_scene::{Gpu, Scene};
use std::{sync::Arc, time::Instant};

const DT: f32 = 1.0 / 60.0;

pub fn run(args: &[String]) -> Result<(), String> {
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| {
        let i = args.iter().position(|a| a == name)?;
        args.get(i + 1).cloned()
    };
    let path = value("--shot").ok_or("uso: --shot salida.png")?;
    let size = value("--size")
        .and_then(|s| {
            let (w, h) = s.split_once('x')?;
            Some((w.parse().ok()?, h.parse().ok()?))
        })
        .unwrap_or((1280, 720));
    let extra: u32 = value("--frames").and_then(|n| n.parse().ok()).unwrap_or(0);

    let models = Arc::new(Models::load());
    let mut game = GameWorld::default();
    game.high_quality = !flag("--low");
    game.overview = flag("--overview");
    if !flag("--home") {
        game.set_world(build_world(&crate::demo::program()));
    }
    if let Some(cell) = value("--at") {
        game.select(Some(cell));
    }
    for _ in 0..360 {
        game.step(DT);
    }
    if flag("--burst") {
        if let Some(id) = game.focused.clone() {
            game.react(&id, true);
            for _ in 0..12 {
                game.step(DT);
            }
        }
    }
    let mut scene = Scene::new(Gpu::own()?, models.clone(), size)?;
    let draw = |scene: &mut Scene, game: &GameWorld| {
        let frame = game.frame(&models);
        scene.render(&frame, &game.camera, game.t, 1.0, game.high_quality);
    };
    // Los personajes tardan un fotograma en aparecer.
    for _ in 0..3 {
        draw(&mut scene, &game);
    }
    if flag("--run") {
        game.keys.right = true;
        game.keys.sprint = true;
    }
    for _ in 0..extra {
        game.step(DT);
        draw(&mut scene, &game);
    }
    if flag("--bench") {
        let mut ms = Vec::new();
        for i in 0..400 {
            let t = Instant::now();
            game.step(DT);
            draw(&mut scene, &game);
            scene.wait();
            if i >= 60 {
                ms.push(t.elapsed().as_secs_f32() * 1000.0);
            }
        }
        ms.sort_by(f32::total_cmp);
        let at = |p: usize| ms[ms.len() * p / 100];
        println!(
            "p50 {:.2} ms, p95 {:.2} ms, p99 {:.2} ms",
            at(50),
            at(95),
            at(99)
        );
    }
    let image = scene.read()?;
    image::RgbaImage::from_raw(image.width, image.height, image.rgba)
        .ok_or("imagen inválida")?
        .save(&path)
        .map_err(|e| e.to_string())?;
    println!("{path}: {}×{}", image.width, image.height);
    Ok(())
}
