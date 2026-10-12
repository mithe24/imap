use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use wasm_bindgen::{JsCast, closure::Closure};
use web_sys::{
    Event, EventTarget, HtmlCanvasElement, PointerEvent, WheelEvent, Window,
};

use crate::error::{Error, Result};
use crate::state::State;

const WHEEL_SENSITIVITY: f32 = 0.0015;

/// A registered DOM listener that unregisters itself on drop.
pub struct Listener {
    target: EventTarget,
    name: &'static str,
    closure: Closure<dyn FnMut(Event)>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.target.remove_event_listener_with_callback(
            self.name,
            self.closure.as_ref().unchecked_ref(),
        );
    }
}

fn listen<E: JsCast>(
    target: &EventTarget,
    name: &'static str,
    mut handler: impl FnMut(E) + 'static,
) -> Result<Listener> {
    let closure = Closure::<dyn FnMut(Event)>::new(move |e: Event| {
        handler(e.unchecked_into())
    });
    target
        .add_event_listener_with_callback(
            name,
            closure.as_ref().unchecked_ref(),
        )
        .map_err(|_| Error::Dom(name))?;
    Ok(Listener {
        target: target.clone(),
        name,
        closure,
    })
}

pub fn attach(
    canvas: &HtmlCanvasElement,
    window: &Window,
    state: &Rc<RefCell<State>>,
) -> Result<Box<[Listener]>> {
    let last = Rc::new(Cell::new(None::<[f32; 2]>));

    let down = listen(canvas, "pointerdown", {
        let (canvas, last) = (canvas.clone(), last.clone());
        move |e: PointerEvent| {
            let _ = canvas.set_pointer_capture(e.pointer_id());
            last.set(Some(pointer_pos(&e)));
        }
    })?;

    let moved = listen(canvas, "pointermove", {
        let (state, last) = (state.clone(), last.clone());
        move |e: PointerEvent| {
            let Some(prev) = last.get() else { return };
            let pos = pointer_pos(&e);
            last.set(Some(pos));
            let mut state = state.borrow_mut();
            state.camera.pan(pos[0] - prev[0], pos[1] - prev[1]);
            state.redraw();
        }
    })?;

    let up = listen(canvas, "pointerup", {
        let last = last.clone();
        move |_: PointerEvent| last.set(None)
    })?;

    let cancel = listen(canvas, "pointercancel", move |_: PointerEvent| {
        last.set(None)
    })?;

    let wheel = listen(canvas, "wheel", {
        let state = state.clone();
        move |e: WheelEvent| {
            e.prevent_default();
            let factor = (-e.delta_y() as f32 * WHEEL_SENSITIVITY).exp();
            let mut state = state.borrow_mut();
            state
                .camera
                .zoom_at([e.offset_x() as f32, e.offset_y() as f32], factor);
            state.redraw();
        }
    })?;

    let resize = listen(window, "resize", {
        let state = state.clone();
        move |_: Event| state.borrow_mut().resize()
    })?;

    Ok(Box::new([down, moved, up, cancel, wheel, resize]))
}

fn pointer_pos(e: &PointerEvent) -> [f32; 2] {
    [e.offset_x() as f32, e.offset_y() as f32]
}
