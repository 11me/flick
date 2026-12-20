use crate::config::Shortcut;
use crate::controller::Controller;
use objc2::rc::Retained;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString, ns_string};
use std::cell::Cell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::size_of;
use std::ptr::{self, NonNull};

type Handle = *mut c_void;
type Status = i32;

const NOT_HANDLED: Status = -9874;
const ALREADY_REGISTERED: Status = -9878;
const SPACE: u32 = 0x31;
const SIGNATURE: u32 = u32::from_be_bytes(*b"Lnch");
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOTKEY_PRESSED: u32 = 5;
const HOTKEY_RELEASED: u32 = 6;

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[repr(C)]
#[derive(Default)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> Handle;
    fn InstallEventHandler(
        target: Handle,
        handler: unsafe extern "C" fn(Handle, Handle, Handle) -> Status,
        count: usize,
        types: *const EventType,
        context: Handle,
        reference: *mut Handle,
    ) -> Status;
    fn RemoveEventHandler(reference: Handle) -> Status;
    fn RegisterEventHotKey(
        key: u32,
        modifiers: u32,
        id: HotKeyId,
        target: Handle,
        options: u32,
        reference: *mut Handle,
    ) -> Status;
    fn UnregisterEventHotKey(reference: Handle) -> Status;
    fn GetEventKind(event: Handle) -> u32;
    fn GetEventParameter(
        event: Handle,
        name: u32,
        desired_type: u32,
        actual_type: *mut u32,
        size: usize,
        actual_size: *mut usize,
        data: Handle,
    ) -> Status;
    // CFArray and its CFDictionary, CFNumber and CFBoolean contents are toll-free bridged.
    fn CopySymbolicHotKeys(array: *mut *mut NSArray<NSDictionary<NSString>>) -> Status;
}

pub struct Handler<'a>(NonNull<c_void>, PhantomData<&'a Controller>);

impl<'a> Handler<'a> {
    pub fn install(controller: &'a Controller) -> Result<Self, Status> {
        let events = [HOTKEY_PRESSED, HOTKEY_RELEASED].map(|kind| EventType {
            class: KEYBOARD,
            kind,
        });
        let mut handle = ptr::null_mut();
        let status = unsafe {
            InstallEventHandler(
                GetApplicationEventTarget(),
                on_hotkey,
                events.len(),
                events.as_ptr(),
                ptr::from_ref(controller).cast_mut().cast(),
                &mut handle,
            )
        };
        NonNull::new(handle)
            .filter(|_| status == 0)
            .map(|handle| Self(handle, PhantomData))
            .ok_or(status)
    }
}

impl Drop for Handler<'_> {
    fn drop(&mut self) {
        unsafe { RemoveEventHandler(self.0.as_ptr()) };
    }
}

unsafe extern "C" fn on_hotkey(_: Handle, event: Handle, context: Handle) -> Status {
    let mut id = HotKeyId::default();
    let status = unsafe {
        GetEventParameter(
            event,
            u32::from_be_bytes(*b"----"),
            u32::from_be_bytes(*b"hkid"),
            ptr::null_mut(),
            size_of::<HotKeyId>(),
            ptr::null_mut(),
            ptr::from_mut(&mut id).cast(),
        )
    };
    if status != 0 || id.signature != SIGNATURE {
        return NOT_HANDLED;
    }

    // The main-thread handler borrows its controller until removal.
    let controller = unsafe { &*context.cast::<Controller>() };
    controller.handle_shortcut(id.id, unsafe { GetEventKind(event) } == HOTKEY_PRESSED);
    0
}

pub struct Registration {
    pub shortcut: Shortcut,
    handle: NonNull<c_void>,
    pressed: Cell<bool>,
}

impl Registration {
    pub fn new(shortcut: Shortcut) -> Result<Self, String> {
        let modifiers = modifier(shortcut);
        let label = shortcut.label();
        if reserved_by_macos(modifiers) {
            return Err(format!(
                "{label} is assigned to a macOS shortcut. Free it in System Settings → Keyboard → Keyboard Shortcuts."
            ));
        }

        let mut handle = ptr::null_mut();
        let status = unsafe {
            RegisterEventHotKey(
                SPACE,
                modifiers,
                HotKeyId {
                    signature: SIGNATURE,
                    id: modifiers,
                },
                GetApplicationEventTarget(),
                1,
                &mut handle, // kEventHotKeyExclusive
            )
        };
        NonNull::new(handle)
            .filter(|_| status == 0)
            .map(|handle| Self {
                shortcut,
                handle,
                pressed: Cell::new(false),
            })
            .ok_or_else(|| match status {
                ALREADY_REGISTERED => format!(
                    "{label} is in use by another app. Choose another shortcut in Flick’s config."
                ),
                _ => format!("Could not register {label} (macOS error {status})."),
            })
    }

    pub fn starts_press(&self, id: u32, pressed: bool) -> bool {
        if id != modifier(self.shortcut) {
            return false;
        }
        let was_pressed = self.pressed.replace(pressed);
        pressed && !was_pressed
    }
}

fn modifier(shortcut: Shortcut) -> u32 {
    match shortcut {
        Shortcut::OptionSpace => 1 << 11,
        Shortcut::CommandSpace => 1 << 8,
    }
}

impl Drop for Registration {
    fn drop(&mut self) {
        unsafe { UnregisterEventHotKey(self.handle.as_ptr()) };
    }
}

fn reserved_by_macos(modifiers: u32) -> bool {
    let mut array = ptr::null_mut();
    if unsafe { CopySymbolicHotKeys(&mut array) } != 0 {
        return false;
    }
    let Some(keys) = (unsafe { Retained::from_raw(array) }) else {
        return false;
    };
    keys.iter().any(|key| {
        let number = |name| {
            key.objectForKey(name)
                .and_then(|value| value.downcast::<NSNumber>().ok())
        };
        number(ns_string!("kHISymbolicHotKeyEnabled")).is_some_and(|value| value.boolValue())
            && number(ns_string!("kHISymbolicHotKeyCode"))
                .is_some_and(|value| value.unsignedIntValue() == SPACE)
            && number(ns_string!("kHISymbolicHotKeyModifiers"))
                .is_some_and(|value| value.unsignedIntValue() == modifiers)
    })
}
