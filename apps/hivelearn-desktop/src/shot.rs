//! Captura sin ventana de la escena 3D (`--shot salida.png [--overview] [--at celda] [--low]`): sirve para
//! revisar el aspecto del juego sin abrir la app. Usa la GPU real; falla con un mensaje si no hay adaptador.

use crate::game::layout::build_world;
use crate::game::world::GameWorld;
use crate::render::gpu::SceneGpu;
use crate::render::models::Models;

pub fn run(args: &[String]) -> Result<(), String> {
    let path = args
        .iter()
        .position(|a| a == "--shot")
        .and_then(|i| args.get(i + 1))
        .ok_or("uso: --shot salida.png")?;
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| {
        args.iter()
            .position(|a| a == name)
            .and_then(|i| args.get(i + 1))
            .cloned()
    };
    let size: (u32, u32) = value("--size")
        .and_then(|s| {
            s.split_once('x')
                .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        })
        .unwrap_or((1280, 720));

    let models = Models::load();
    let mut game = GameWorld::default();
    game.high_quality = !flag("--low");
    game.overview = flag("--overview");
    game.set_world(build_world(&crate::demo::program()));
    if let Some(cell) = value("--at") {
        game.select(Some(cell));
    }
    for _ in 0..360 {
        game.step(1.0 / 60.0);
    }
    if flag("--burst") {
        if let Some(id) = game.focused.clone() {
            game.react(&id, true);
            for _ in 0..12 {
                game.step(1.0 / 60.0);
            }
        }
    }

    let instance = wgpu::Instance::default();
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|e| format!("sin adaptador gráfico: {e}"))?;
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .map_err(|e| format!("sin dispositivo: {e}"))?;
    let mut gpu = SceneGpu::new(&device, None, models.meshes.clone());
    let frame = game.frame(&models).flatten(&models);
    let mut encoder = device.create_command_encoder(&Default::default());
    gpu.render(
        &device,
        &queue,
        &mut encoder,
        &frame,
        &game.camera,
        game.t,
        size,
        1.0,
        game.high_quality,
    );
    queue.submit([encoder.finish()]);
    let (w, h, pixels) = gpu
        .read_out(&device, &queue)
        .ok_or("no se pudo leer la imagen")?;
    image::RgbaImage::from_raw(w, h, pixels)
        .ok_or("imagen inválida")?
        .save(path)
        .map_err(|e| e.to_string())?;
    println!("{path}: {w}×{h}, {} dibujos", frame.draws.len());
    Ok(())
}
