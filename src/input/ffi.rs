//! libibus ABI. Only this module touches GLib-owned pointers. All callbacks
//! run on the IBus main thread and release the Field borrow before calling GLib.
use super::{Content, Field, Output, runtime};
use punto_rs::Detector;
use std::cell::RefCell;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::ptr::{NonNull, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT: AtomicUsize = AtomicUsize::new(1);
const SERVICE: &CStr = c"org.freedesktop.IBus.PuntoRs";
const NAME: &CStr = c"punto-rs";

macro_rules! opaque {
    ($($name:ident),*) => {
        $(
            #[repr(C)]
            struct $name { _private: [u8; 0] }
        )*
    }
}
opaque!(
    Bus,
    Connection,
    Factory,
    Engine,
    Component,
    Description,
    Text
);
type Str = *const c_char;
type Data = *mut RefCell<Field>;
type Callback = unsafe extern "C" fn();

#[link(name = "libibus-1.0.so.5", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn ibus_init();
    fn ibus_main();
    fn ibus_quit();
    fn ibus_bus_new() -> *mut Bus;
    fn ibus_bus_is_connected(bus: *mut Bus) -> c_int;
    fn ibus_bus_get_connection(bus: *mut Bus) -> *mut Connection;
    fn ibus_bus_request_name(bus: *mut Bus, name: Str, flags: c_uint) -> c_uint;
    fn ibus_bus_register_component(bus: *mut Bus, component: *mut Component) -> c_int;
    fn ibus_factory_new(connection: *mut Connection) -> *mut Factory;
    fn ibus_engine_new(name: Str, path: Str, connection: *mut Connection) -> *mut Engine;
    fn ibus_component_new(
        name: Str,
        description: Str,
        version: Str,
        license: Str,
        author: Str,
        homepage: Str,
        command: Str,
        domain: Str,
    ) -> *mut Component;
    fn ibus_engine_desc_new(
        name: Str,
        longname: Str,
        description: Str,
        language: Str,
        license: Str,
        author: Str,
        icon: Str,
        layout: Str,
    ) -> *mut Description;
    fn ibus_component_add_engine(component: *mut Component, desc: *mut Description);
    fn ibus_text_new_from_string(text: Str) -> *mut Text;
    fn ibus_text_append_attribute(
        text: *mut Text,
        kind: c_uint,
        value: c_uint,
        start: c_uint,
        end: c_int,
    );
    fn ibus_text_get_text(text: *mut Text) -> Str;
    fn ibus_engine_get_surrounding_text(
        engine: *mut Engine,
        text: *mut *mut Text,
        cursor: *mut c_uint,
        anchor: *mut c_uint,
    );
    fn ibus_engine_delete_surrounding_text(engine: *mut Engine, offset: c_int, count: c_uint);
    fn ibus_engine_get_content_type(engine: *mut Engine, purpose: *mut u32, hints: *mut u32);
    fn ibus_engine_commit_text(engine: *mut Engine, text: *mut Text);
    fn ibus_engine_update_preedit_text_with_mode(
        engine: *mut Engine,
        text: *mut Text,
        cursor: c_uint,
        visible: c_int,
        mode: c_int,
    );
}

#[link(name = "libgobject-2.0.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn g_signal_connect_data(
        object: *mut c_void,
        signal: Str,
        handler: Callback,
        data: *mut c_void,
        notify: Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>,
        flags: c_uint,
    ) -> usize;
    fn g_object_take_ref(object: *mut c_void) -> *mut c_void;
    fn g_object_unref(object: *mut c_void);
    fn g_object_set_data_full(
        object: *mut c_void,
        name: Str,
        data: *mut c_void,
        destroy: unsafe extern "C" fn(*mut c_void),
    );
}
#[link(name = "libxkbcommon.so.0", kind = "dylib", modifiers = "+verbatim")]
unsafe extern "C" {
    fn xkb_keysym_to_utf32(keysym: c_uint) -> c_uint;
}

pub(super) fn character(key: u32) -> Option<char> {
    // SAFETY: libxkbcommon accepts any 32-bit keysym and returns 0 for unmapped keys.
    char::from_u32(unsafe { xkb_keysym_to_utf32(key) }).filter(|c| !c.is_control())
}

struct Owned<T>(NonNull<T>);
impl<T> Owned<T> {
    // SAFETY: caller transfers a new GObject reference to this owner.
    unsafe fn take(p: *mut T) -> Result<Self, String> {
        let object = NonNull::new(p).ok_or("IBus allocation failed")?;
        // Sink only floating references, without incrementing an owned one.
        unsafe {
            g_object_take_ref(object.as_ptr().cast());
        }
        Ok(Self(object))
    }
    fn ptr(&self) -> *mut T {
        self.0.as_ptr()
    }
}
impl<T> Drop for Owned<T> {
    fn drop(&mut self) {
        // SAFETY: take only accepts an owned reference, released exactly once.
        unsafe {
            g_object_unref(self.ptr().cast());
        }
    }
}

// GCallback erases the function type at the ABI boundary. Require the exact
// signal signature at each call site, then erase only the checked function.
macro_rules! connect {
    ($obj:expr,$name:expr,$func:ident,$ty:ty,$data:expr) => {{
        let typed: $ty = $func;
        let callback = std::mem::transmute::<$ty, Callback>(typed);
        g_signal_connect_data($obj.cast(), $name.as_ptr(), callback, $data.cast(), None, 0) != 0
    }};
}

unsafe extern "C" fn drop_field(ptr: *mut c_void) {
    if !ptr.is_null() {
        // SAFETY: the sole Box is transferred to g_object_set_data_full in create.
        unsafe {
            drop(Box::from_raw(ptr.cast::<RefCell<Field>>()));
        }
    }
}

const PREEDIT_CLEAR: i32 = 0;
const IBUS_ATTR_TYPE_UNDERLINE: c_uint = 1;
const IBUS_ATTR_UNDERLINE_NONE: c_uint = 0;

unsafe fn update(engine: NonNull<Engine>, text: &CStr, cursor: u32) {
    // SAFETY: libibus copies UTF-8 bytes and consumes the floating Text reference.
    unsafe {
        let t = ibus_text_new_from_string(text.as_ptr());
        if !t.is_null() {
            // Clients may underline unstyled preedit by default. Style only
            // the visible composition, never the committed text.
            if cursor != 0 {
                ibus_text_append_attribute(
                    t,
                    IBUS_ATTR_TYPE_UNDERLINE,
                    IBUS_ATTR_UNDERLINE_NONE,
                    0,
                    cursor as c_int,
                );
            }
            ibus_engine_update_preedit_text_with_mode(
                engine.as_ptr(),
                t,
                cursor,
                (cursor != 0) as i32,
                PREEDIT_CLEAR,
            );
        }
    }
}

unsafe fn reset_field(engine: *mut Engine, ptr: Data, focused: Option<bool>) {
    // SAFETY: user data lives as long as the engine emitting this signal.
    let (Some(engine), Some(state)) = (NonNull::new(engine), unsafe { ptr.as_ref() }) else {
        return;
    };
    let Ok(mut field) = state.try_borrow_mut() else {
        return;
    };
    let visible = !field.buffer.is_empty() && !field.direct.pending();
    if let Some(focus) = focused {
        field.focus(focus);
    } else {
        field.reset();
    }
    drop(field);
    if visible {
        unsafe {
            update(engine, c"", 0);
        }
    }
}

unsafe fn public_text(e: *mut Engine) -> bool {
    let mut content = Content::default();
    unsafe {
        ibus_engine_get_content_type(e, &mut content.purpose, &mut content.hints);
    }
    content.purpose == Content::TEXT && content.allowed(false)
}

unsafe fn request_context(e: *mut Engine, p: Data) {
    // All NULL outputs request future context notifications from IBus.
    if let Some(cell) = unsafe { p.as_ref() }
        && cell
            .try_borrow()
            .is_ok_and(|f| f.focused && f.direct.capable)
        && unsafe { public_text(e) }
    {
        unsafe {
            ibus_engine_get_surrounding_text(e, null_mut(), null_mut(), null_mut());
        }
    }
}
unsafe extern "C" fn capabilities(e: *mut Engine, caps: u32, p: Data) {
    const SURROUNDING_TEXT: u32 = 1 << 5;
    if let Some(cell) = unsafe { p.as_ref() }
        && let Ok(mut f) = cell.try_borrow_mut()
    {
        f.direct.capable = caps & SURROUNDING_TEXT != 0;
        if !f.direct.capable && f.direct.pending() {
            f.reset();
        }
    }
    unsafe {
        request_context(e, p);
    }
}
unsafe extern "C" fn surrounding(
    e: *mut Engine,
    text: *mut Text,
    cursor: u32,
    anchor: u32,
    p: Data,
) {
    // IBus owns both the text and its UTF-8 bytes for this callback only.
    let Some(cell) = (unsafe { p.as_ref() }) else {
        return;
    };
    let Ok(mut f) = cell.try_borrow_mut() else {
        return;
    };
    if !f.direct.capable || !f.focused || !unsafe { public_text(e) } {
        return;
    }
    let ptr = if text.is_null() {
        std::ptr::null()
    } else {
        unsafe { ibus_text_get_text(text) }
    };
    let value = if ptr.is_null() {
        None
    } else {
        unsafe { CStr::from_ptr(ptr) }.to_str().ok()
    };
    if let Some(value) = value {
        f.direct.confirm(value, cursor as usize, anchor as usize);
    } else if f.direct.pending() {
        f.reset();
    } else {
        f.direct.reset();
    }
}
unsafe extern "C" fn enable(e: *mut Engine, p: Data) {
    unsafe {
        request_context(e, p);
    }
    runtime::active(true);
}
unsafe extern "C" fn disable(e: *mut Engine, p: Data) {
    runtime::active(false);
    unsafe { reset_field(e, p, Some(false)) }
}
unsafe extern "C" fn focus_in(e: *mut Engine, p: Data) {
    unsafe {
        reset_field(e, p, Some(true));
        request_context(e, p);
    }
}
unsafe extern "C" fn focus_out(e: *mut Engine, p: Data) {
    unsafe { reset_field(e, p, Some(false)) }
}
unsafe extern "C" fn reset(e: *mut Engine, p: Data) {
    unsafe { reset_field(e, p, None) }
}
unsafe extern "C" fn content(e: *mut Engine, _purpose: u32, _hints: u32, p: Data) {
    unsafe { reset_field(e, p, None) }
}

unsafe extern "C" fn key_event(e: *mut Engine, key: u32, _code: u32, state: u32, ptr: Data) -> i32 {
    // SAFETY: the signal sender owns the state for the lifetime of the callback.
    let (Some(engine), Some(cell)) = (NonNull::new(e), unsafe { ptr.as_ref() }) else {
        return 0;
    };
    // IBus only emits set-content-type on changes, including across focus changes.
    let mut ct = Content::default();
    unsafe {
        ibus_engine_get_content_type(e, &mut ct.purpose, &mut ct.hints);
    }
    let Ok(mut field) = cell.try_borrow_mut() else {
        return 0;
    };
    let public = ct.purpose == Content::TEXT && ct.allowed(false) && field.focused;
    const RELEASE: u32 = 1 << 30;
    if field.direct.pending() && (!public || !field.direct.ready()) {
        // Releases may arrive before the application's edit confirmation.
        if public && state & RELEASE != 0 {
            return 0;
        }
        // No confirmation, moved caret or changed selection: never guess
        // how many characters to erase. Start fresh with regular preedit.
        field.reset();
    }
    let direct = public
        && field.direct.capable
        && field.direct.ready()
        && (field.buffer.is_empty() || field.direct.pending());
    let output = runtime::key(&mut field, ct, key, state);
    let (mut text, commit, handled) = match output {
        Output::Pass => {
            if state & RELEASE == 0 && !matches!(key, 0xffe1..=0xffee | 0xfe03) {
                field.direct.reset();
            }
            return 0;
        }
        Output::ClearAndPass => {
            drop(field);
            unsafe { update(engine, c"", 0) };
            return 0;
        }
        Output::Handled => return 1,
        Output::Preview(word) => (word, false, true),
        Output::Commit(word, handled) => (word, true, handled),
    };
    let (remove, start) = if direct {
        field.direct.change(&text, commit)
    } else {
        field.direct.reset();
        (0, 0)
    };
    drop(field);
    let cursor = text.chars().count() as u32;
    // The buffer has reserved space for the terminator. Avoid a CString copy.
    text.push('\0');
    let Ok(c_text) = CStr::from_bytes_with_nul(&text.as_bytes()[start..]) else {
        return 0;
    };
    // SAFETY: e is the live sender, c_text is valid until the calls return.
    unsafe {
        if direct || commit {
            if !direct {
                update(engine, c"", 0);
            }
            // Create the replacement before deleting a verified suffix.
            let replacement = if c_text.to_bytes().is_empty() {
                None
            } else {
                let Some(t) = NonNull::new(ibus_text_new_from_string(c_text.as_ptr())) else {
                    return 0;
                };
                Some(t)
            };
            if remove > 0 {
                ibus_engine_delete_surrounding_text(e, -(remove as i32), remove);
            }
            if let Some(t) = replacement {
                ibus_engine_commit_text(e, t.as_ptr());
            }
        } else {
            update(engine, c_text, cursor);
        }
    }
    handled as i32
}

type CapsFn = unsafe extern "C" fn(*mut Engine, u32, Data);
type SurroundFn = unsafe extern "C" fn(*mut Engine, *mut Text, u32, u32, Data);
type KeyFn = unsafe extern "C" fn(*mut Engine, u32, u32, u32, Data) -> i32;
type ContentFn = unsafe extern "C" fn(*mut Engine, u32, u32, Data);
type EventFn = unsafe extern "C" fn(*mut Engine, Data);
type FactoryFn = unsafe extern "C" fn(*mut Factory, Str, *mut Connection) -> *mut Engine;
type DisconnectFn = unsafe extern "C" fn(*mut Bus, *mut c_void);

unsafe extern "C" fn create(_: *mut Factory, name: Str, conn: *mut Connection) -> *mut Engine {
    // SAFETY: IBus passes a nul-terminated engine name. The bus owns conn until
    // the factory is dropped. Newly created engines transfer to IBus on success.
    if name.is_null() || conn.is_null() || unsafe { CStr::from_ptr(name) } != NAME {
        return null_mut();
    }
    let Ok(path) = CString::new(format!(
        "/org/freedesktop/IBus/Engine/PuntoRs/{}",
        NEXT.fetch_add(1, Ordering::Relaxed)
    )) else {
        return null_mut();
    };
    unsafe {
        let e = ibus_engine_new(name, path.as_ptr(), conn);
        if e.is_null() {
            return null_mut();
        }
        let p = Box::into_raw(Box::new(RefCell::new(Field::default())));
        g_object_set_data_full(e.cast(), c"punto-field".as_ptr(), p.cast(), drop_field);
        if connect!(e, c"process-key-event", key_event, KeyFn, p)
            && connect!(e, c"set-capabilities", capabilities, CapsFn, p)
            && connect!(e, c"set-surrounding-text", surrounding, SurroundFn, p)
            && connect!(e, c"set-content-type", content, ContentFn, p)
            && connect!(e, c"focus-in", focus_in, EventFn, p)
            && connect!(e, c"focus-out", focus_out, EventFn, p)
            && connect!(e, c"enable", enable, EventFn, p)
            && connect!(e, c"disable", disable, EventFn, p)
            && connect!(e, c"reset", reset, EventFn, p)
        {
            e
        } else {
            g_object_take_ref(e.cast());
            g_object_unref(e.cast());
            null_mut()
        }
    }
}

unsafe extern "C" fn disconnected(_: *mut Bus, _: *mut c_void) {
    unsafe {
        ibus_quit();
    }
}

pub fn run(detector: Detector, register: bool) -> Result<(), String> {
    runtime::start(detector)?;
    // SAFETY: one GLib main thread, non-null constructors, and scoped owners.
    // The factory is dropped before the bus, including on early returns.
    unsafe {
        ibus_init();
        let bus = Owned::take(ibus_bus_new())?;
        if ibus_bus_is_connected(bus.ptr()) == 0 {
            return Err("IBus is unavailable. Start this engine from an IBus session.".into());
        }
        let conn = NonNull::new(ibus_bus_get_connection(bus.ptr())).ok_or("No IBus connection")?;
        let factory = Owned::take(ibus_factory_new(conn.as_ptr()))?;
        if !connect!(
            factory.ptr(),
            c"create-engine",
            create,
            FactoryFn,
            conn.as_ptr()
        ) || !connect!(
            bus.ptr(),
            c"disconnected",
            disconnected,
            DisconnectFn,
            null_mut::<c_void>()
        ) {
            return Err("IBus signal registration failed".into());
        }
        let ok = if register {
            let blank = c"".as_ptr();
            let title = c"Punto RS (EN / RU)".as_ptr();
            let component = Owned::take(ibus_component_new(
                SERVICE.as_ptr(),
                title,
                c"0.1.0".as_ptr(),
                blank,
                blank,
                blank,
                blank,
                blank,
            ))?;
            let desc = NonNull::new(ibus_engine_desc_new(
                NAME.as_ptr(),
                title,
                title,
                c"en".as_ptr(),
                blank,
                blank,
                c"ibus-keyboard".as_ptr(),
                c"us".as_ptr(),
            ))
            .ok_or("No engine descriptor")?;
            ibus_component_add_engine(component.ptr(), desc.as_ptr());
            ibus_bus_register_component(bus.ptr(), component.ptr()) != 0
        } else {
            ibus_bus_request_name(bus.ptr(), SERVICE.as_ptr(), 4) == 1
        };
        if !ok {
            return Err("IBus refused registration".into());
        }
        eprintln!("punto-rs: ready (IBus)");
        ibus_main();
    }
    Ok(())
}
