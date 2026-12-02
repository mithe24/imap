use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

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
    Ok(Listener { target: target.clone(), name, closure })
}

#[derive(Default)]
pub struct RoomHooks {
    next: u32,
    pub callbacks: BTreeMap<u32, js_sys::Function>,
}

impl RoomHooks {
    pub fn register(&mut self, callback: js_sys::Function) -> u32 {
        let handle = self.next;
        self.next = handle.checked_add(1).expect("room hook handles exhausted");
        self.callbacks.insert(handle, callback);
        handle
    }
}

struct Press {
    pointer: i32,
    last: [f32; 2],
    dragging: bool,
    room: Option<(i32, String)>,
}

impl Press {
    fn pan_to(&mut self, pos: [f32; 2], state: &mut State) {
        let dx = pos[0] - self.last[0];
        let dy = pos[1] - self.last[1];
        if dx.hypot(dy) > 5.0 {
            self.dragging = true;
        }
        if self.dragging && (dx != 0.0 || dy != 0.0) {
            self.last = pos;
            state.camera.pan(dx, dy);
            state.redraw();
        }
    }
}

pub fn attach(
    canvas: &HtmlCanvasElement,
    window: &Window,
    state: &Rc<RefCell<State>>,
    hooks: &Rc<RefCell<RoomHooks>>,
) -> Result<Box<[Listener]>> {
    let press = Rc::new(RefCell::new(None::<Press>));
    let down = listen(canvas, "pointerdown", {
        let (canvas, state, hooks, press) =
            (canvas.clone(), state.clone(), hooks.clone(), press.clone());
        move |e: PointerEvent| {
            let mut active = press.borrow_mut();
            if let Some(active) = active.as_mut() {
                active.room = None;
                return;
            }
            if !e.is_primary() {
                return;
            }
            let pos = pointer_pos(&e);
            let room =
                if e.button() == 0 && !hooks.borrow().callbacks.is_empty() {
                    state.borrow().room_at(pos)
                } else {
                    None
                };
            let _ = canvas.set_pointer_capture(e.pointer_id());
            *active = Some(Press {
                pointer: e.pointer_id(),
                last: pos,
                dragging: false,
                room,
            });
        }
    })?;
    let moved = listen(canvas, "pointermove", {
        let (state, press) = (state.clone(), press.clone());
        move |e: PointerEvent| {
            if let Some(active) = press
                .borrow_mut()
                .as_mut()
                .filter(|p| p.pointer == e.pointer_id())
            {
                active.pan_to(pointer_pos(&e), &mut state.borrow_mut());
            }
        }
    })?;
    let up = listen(canvas, "pointerup", {
        let (state, hooks, press) =
            (state.clone(), hooks.clone(), press.clone());
        move |e: PointerEvent| {
            let Some(mut active) =
                press.borrow_mut().take_if(|p| p.pointer == e.pointer_id())
            else {
                return;
            };
            let pos = pointer_pos(&e);
            active.pan_to(pos, &mut state.borrow_mut());
            let Some(room) = active.room else { return };
            if active.dragging
                || e.button() != 0
                || state.borrow().room_at(pos).as_ref() != Some(&room)
            {
                return;
            }
            let event = js_sys::Object::new();
            js_sys::Reflect::set(&event, &"roomId".into(), &room.1.into())
                .unwrap();
            js_sys::Reflect::set(&event, &"ordinal".into(), &room.0.into())
                .unwrap();
            let callbacks: Vec<_> =
                hooks.borrow().callbacks.values().cloned().collect();
            for callback in callbacks {
                if let Err(error) =
                    callback.call1(&wasm_bindgen::JsValue::UNDEFINED, &event)
                {
                    web_sys::console::error_1(&error);
                }
            }
        }
    })?;
    let cancel_on = |name| {
        let press = press.clone();
        listen(canvas, name, move |e: PointerEvent| {
            press.borrow_mut().take_if(|p| p.pointer == e.pointer_id());
        })
    };
    let cancel = cancel_on("pointercancel")?;
    let lost = cancel_on("lostpointercapture")?;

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

    Ok(Box::new([down, moved, up, cancel, lost, wheel, resize]))
}

fn pointer_pos(e: &PointerEvent) -> [f32; 2] {
    [e.offset_x() as f32, e.offset_y() as f32]
}
