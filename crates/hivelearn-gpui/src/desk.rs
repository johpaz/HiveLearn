//! La ventana: une el estado, los campos, la escena y los eventos de teclado y ratón.

use crate::app::{Screen, State};
use crate::fields::Fields;
use crate::kit::Ui;
use crate::stage::Stage;
use crate::{hud, input, screens};
use gpui::{prelude::*, *};
use gpui_components::{Root, Theme, ThemeMode};
use std::time::Instant;

/// Lo que la app hace en cada fotograma: aplicar los resultados que llegaron y lanzar los trabajos pendientes.
pub type Tick = fn(&mut State, f64);

pub struct Desk {
    pub state: State,
    pub fields: Fields,
    pub focus: FocusHandle,
    stage: Stage,
    tick: Tick,
    start: Instant,
    /// Dónde empezó el arrastre sobre la escena, si hay uno.
    drag: Option<Point<Pixels>>,
}

impl Desk {
    pub fn new(
        state: State,
        tick: Tick,
        audio: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        // Si la ventana pierde el foco no llega el «soltar» de la tecla: se sueltan todas aquí.
        cx.observe_window_activation(window, |desk, window, _| {
            if !window.is_window_active() {
                desk.state.game.keys = Default::default();
            }
        })
        .detach();
        Desk {
            state,
            fields: Fields::default(),
            focus,
            stage: Stage::new(audio),
            tick,
            start: Instant::now(),
            drag: None,
        }
    }

    fn key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            // Se está escribiendo en un campo: Escape devuelve el teclado al juego y lo demás es texto.
            if e.keystroke.key == "escape" && self.state.screen == Screen::Game {
                self.focus.focus(window, cx);
                cx.notify();
            }
            return;
        }
        if hivelearn_ui::input::key_down(&mut self.state, &input::translate(&e.keystroke)) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn drag_move(&mut self, e: &MouseMoveEvent) {
        let (Some(from), Screen::Game) = (self.drag, self.state.screen) else {
            return;
        };
        let s = &mut self.state;
        let (dx, dy) = (
            f32::from(e.position.x - from.x),
            f32::from(e.position.y - from.y),
        );
        if dx.abs() > 5. || dy.abs() > 5. {
            s.game
                .orbit((dx - s.drag_last.0) * 0.007, (dy - s.drag_last.1) * 0.005);
            s.drag_last = (dx, dy);
        }
    }

    /// Un clic (arrastre sin recorrido) elige la celda de debajo o manda a la abeja a ese punto del suelo.
    fn drag_end(&mut self, e: &MouseUpEvent) {
        let (Some(from), Screen::Game) = (self.drag.take(), self.state.screen) else {
            return;
        };
        let (x, y) = (f32::from(e.position.x), f32::from(e.position.y));
        if (x - f32::from(from.x)).abs() < 5. && (y - f32::from(from.y)).abs() < 5. {
            let s = &mut self.state;
            if let Some(id) = s.game.click(x, y, s.viewport) {
                s.select(Some(id));
            }
        }
    }

    fn scene_layer(&self, picture: Option<AnyElement>, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|desk, e: &MouseDownEvent, window, cx| {
                    desk.focus.focus(window, cx);
                    desk.drag = Some(e.position);
                    desk.state.drag_last = (0., 0.);
                    // Si no, el contenedor de la ventana quitaría el foco al juego.
                    window.prevent_default();
                }),
            )
            .on_scroll_wheel(cx.listener(|desk, e: &ScrollWheelEvent, _, _| {
                if desk.state.screen == Screen::Game {
                    let dy = f32::from(e.delta.pixel_delta(px(16.)).y);
                    desk.state.game.zoom((1. - dy * 0.004).clamp(0.8, 1.25));
                }
            }))
            .children(picture)
    }
}

impl Render for Desk {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        window.request_animation_frame();
        (self.tick)(&mut self.state, self.start.elapsed().as_secs_f64());
        self.fields.pull(&mut self.state, &self.focus, window, cx);
        if !self.focus.is_focused(window) {
            self.state.game.keys = Default::default();
        }
        let picture = self.stage.advance(&mut self.state, window);
        let mut ui = Ui {
            s: &self.state,
            fields: &mut self.fields,
            window,
            cx,
        };
        let overlay = if self.state.screen == Screen::Game {
            hud::view(&mut ui)
        } else {
            vec![screens::view(&mut ui)]
        };
        // El campo que tenía el foco pudo irse con su pantalla: el teclado vuelve al juego.
        if !self.focus.is_focused(window) && !self.fields.focused(window, cx) {
            self.focus.focus(window, cx);
        }
        div()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(rgb(0x070a18))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(|desk, e: &KeyUpEvent, _, _| {
                hivelearn_ui::input::key_up(&mut desk.state, &input::translate(&e.keystroke));
            }))
            // El arrastre sigue aunque el ratón pase por encima de un panel.
            .on_mouse_move(cx.listener(|desk, e: &MouseMoveEvent, _, _| {
                if e.dragging() {
                    desk.drag_move(e)
                } else {
                    desk.drag = None
                }
            }))
            .capture_any_mouse_up(cx.listener(|desk, e: &MouseUpEvent, _, cx| {
                if e.button == MouseButton::Left {
                    desk.drag_end(e);
                    cx.notify();
                }
            }))
            .child(self.scene_layer(picture, cx))
            .children(overlay)
    }
}

fn theme(cx: &mut App) {
    use crate::kit::*;
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        t.font_size = px(14.);
        t.foreground = fg();
        t.muted_foreground = dim();
        t.caret = cyan();
        t.ring = cyan();
        t.selection = cyan().opacity(0.35);
        t.background = hex(0x070a18);
    });
}

/// Abre la ventana y no vuelve hasta que se cierra.
pub fn run(state: State, tick: Tick, audio: bool) {
    gpui_platform::application().run(move |cx: &mut App| {
        gpui_components::init(cx);
        theme(cx);
        #[cfg(not(target_os = "windows"))]
        {
            let (features, limits) = hivelearn_scene::requirements();
            cx.set_gpu_requirements(Box::new(gpui_wgpu::WgpuDeviceRequirements {
                features,
                limits: Some(limits),
            }));
        }
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit()
            }
        })
        .detach();
        let bounds = Bounds::centered(None, size(px(1280.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(960.), px(600.))),
            titlebar: Some(TitlebarOptions {
                title: Some("HiveLearn".into()),
                ..Default::default()
            }),
            app_id: Some("hivelearn".into()),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            let desk = cx.new(|cx| Desk::new(state, tick, audio, window, cx));
            cx.new(|cx| Root::new(desk, window, cx))
        });
        if let Err(e) = opened {
            eprintln!("No se pudo abrir la ventana: {e}");
            cx.quit();
        }
        cx.activate(true);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Event;
    use crate::program::fixtures::program;
    // `gpui::*` trae su propio `test`, que se llamaría a sí mismo.
    use core::prelude::v1::test;

    fn open(cx: &mut TestAppContext, state: State) -> (Entity<Desk>, &mut VisualTestContext) {
        cx.update(gpui_components::init);
        cx.add_window_view(|window, cx| Desk::new(state, |_, _| {}, false, window, cx))
    }

    #[gpui::test]
    fn typing_in_a_field_never_moves_the_bee(cx: &mut TestAppContext) {
        let mut state = State::default();
        state.apply(Event::Boot(Ok(Some(program(false)))));
        let (desk, cx) = open(cx, state);
        cx.run_until_parked();

        cx.simulate_keystrokes("w");
        desk.update(cx, |d, _| {
            assert!(d.state.game.keys.any(), "sin campo activo, W vuela")
        });

        let field = desk.read_with(cx, |d, cx| d.fields.handle("cell/open", cx));
        cx.update(|window, cx| field.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_input("was");
        cx.run_until_parked();
        desk.update(cx, |d, _| {
            assert_eq!(d.state.open.text, "was");
            assert!(
                !d.state.game.keys.any(),
                "escribiendo, la abeja no se mueve"
            );
        });

        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        cx.simulate_keystrokes("d");
        desk.update(cx, |d, _| {
            assert!(d.state.game.keys.right, "Escape devuelve el teclado");
            assert_eq!(d.state.open.text, "was");
        });
    }

    #[gpui::test]
    fn fields_follow_the_state_and_enter_submits(cx: &mut TestAppContext) {
        let mut state = State::default();
        state.screen = Screen::Intent;
        state.topic.text = "Fracciones".into();
        let (desk, cx) = open(cx, state);
        cx.run_until_parked();
        desk.update(cx, |d, cx| {
            d.state.goal.text = "Ayudar en casa".into();
            cx.notify();
        });
        cx.run_until_parked();
        let field = desk.read_with(cx, |d, cx| d.fields.handle("intent/goal", cx));
        cx.update(|window, cx| field.focus(window, cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        desk.update(cx, |d, _| {
            assert_eq!(d.state.goal.text, "Ayudar en casa");
            assert_eq!(d.state.screen, Screen::Generating);
        });
    }

    #[gpui::test]
    fn the_mouse_turns_the_camera_only_outside_the_panels(cx: &mut TestAppContext) {
        let mut state = State::default();
        state.apply(Event::Boot(Ok(Some(program(false)))));
        let (desk, cx) = open(cx, state);
        cx.run_until_parked();
        let width = cx.update(|window, _| window.viewport_size().width);
        let camera = |cx: &mut VisualTestContext| {
            desk.read_with(cx, |d, _| (d.state.game.cam_yaw, d.state.game.cam_zoom))
        };
        let gesture = |cx: &mut VisualTestContext, at: Point<Pixels>| {
            let to = at + point(px(60.), px(0.));
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_move(to, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
            cx.simulate_event(ScrollWheelEvent {
                position: at,
                delta: ScrollDelta::Lines(point(0., 3.)),
                ..Default::default()
            });
        };
        let before = camera(cx);
        gesture(cx, point(width - px(200.), px(150.)));
        assert_eq!(camera(cx), before, "sobre el panel no pasa nada");
        gesture(cx, point(px(300.), px(300.)));
        let after = camera(cx);
        assert!(after.0 != before.0, "arrastrar gira");
        assert!(after.1 < before.1, "la rueda acerca");
    }

    #[gpui::test]
    fn losing_the_window_releases_the_keys(cx: &mut TestAppContext) {
        let mut state = State::default();
        state.apply(Event::Boot(Ok(Some(program(false)))));
        let (desk, cx) = open(cx, state);
        cx.update(|window, _| window.activate());
        cx.run_until_parked();
        cx.simulate_keystrokes("w");
        assert!(desk.read_with(cx, |d, _| d.state.game.keys.any()));
        cx.deactivate_window();
        cx.run_until_parked();
        assert!(!desk.read_with(cx, |d, _| d.state.game.keys.any()));
    }
}
