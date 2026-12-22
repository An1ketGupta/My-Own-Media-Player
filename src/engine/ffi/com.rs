//! Calls to COM interfaces through their documented method tables, because the Windows bindings
//! in use carry no COM interfaces.
use std::ffi::c_void;

pub type Object = *mut c_void;

/// Function pointer in `slot` of a COM object's method table.
///
/// # Safety
/// `object` must be a live COM interface whose table has more than `slot` entries.
pub unsafe fn method(object: Object, slot: usize) -> *const c_void {
    // SAFETY: A COM interface pointer points to a pointer to its method table (caller).
    unsafe { *(*object.cast::<*const *const c_void>()).add(slot) }
}

/// Give up one reference.
///
/// # Safety
/// `object` must be a live COM interface; the caller must not use this reference again.
pub unsafe fn release(object: Object) {
    // SAFETY: Slot 2 of every COM interface is IUnknown::Release with this signature.
    unsafe {
        let call: unsafe extern "system" fn(Object) -> u32 = std::mem::transmute(method(object, 2));
        call(object);
    }
}
