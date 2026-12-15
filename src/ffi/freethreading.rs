// SPDX-License-Identifier: MPL-2.0
// Copyright ijl (2026)

use crate::ffi::PyObject;
#[cfg(Py_GIL_DISABLED)]
use crate::ffi::{PyStrRef, PyTypeRef};

/// Runs `f` inside the critical section of `ob` on free-threaded builds.
/// CPython suspends the section while the thread blocks or runs Python code,
/// so items borrowed from `ob` must be held across such calls; see `HeldRefs`.
#[inline(always)]
pub(crate) fn with_critical_section<R>(ob: *mut PyObject, f: impl FnOnce() -> R) -> R {
    #[cfg(Py_GIL_DISABLED)]
    {
        let mut cs = core::mem::MaybeUninit::<pyo3_ffi::PyCriticalSection>::uninit();
        unsafe { pyo3_ffi::PyCriticalSection_Begin(cs.as_mut_ptr(), ob) };
        let ret = f();
        unsafe { pyo3_ffi::PyCriticalSection_End(cs.as_mut_ptr()) };
        ret
    }
    #[cfg(not(Py_GIL_DISABLED))]
    {
        let _ = ob;
        f()
    }
}

/// References to container items borrowed under a critical section. Leaves
/// that can neither run Python code nor lock another object are not held.
#[cfg(Py_GIL_DISABLED)]
pub(crate) struct HeldRefs {
    item: [*mut PyObject; 2],
    item_len: usize,
    kept: Vec<*mut PyObject>,
    keep: bool,
}

#[cfg(Py_GIL_DISABLED)]
impl Default for HeldRefs {
    fn default() -> Self {
        Self {
            item: [core::ptr::null_mut(); 2],
            item_len: 0,
            kept: Vec::new(),
            keep: false,
        }
    }
}

#[cfg(Py_GIL_DISABLED)]
impl HeldRefs {
    /// Holds every item until drop, for callers that collect items first.
    pub fn keep_all(&mut self) {
        self.keep = true;
    }

    /// Holds `ob` unless it is a leaf; returns whether it was held.
    #[inline(always)]
    pub fn hold(&mut self, ob: *mut PyObject) -> bool {
        let held = self.keep || !is_lock_free_leaf(ob);
        if held {
            self.push(ob);
        }
        held
    }

    /// Holds a dict entry. A held key can suspend the section before its
    /// value is used, so then the value is held too.
    #[inline(always)]
    pub fn hold_pair(&mut self, key: *mut PyObject, value: *mut PyObject) {
        if self.hold(key) {
            self.push(value);
        } else {
            self.hold(value);
        }
    }

    fn push(&mut self, ob: *mut PyObject) {
        unsafe { crate::ffi::Py_INCREF(ob) };
        if self.keep {
            self.kept.push(ob);
        } else {
            self.item[self.item_len] = ob;
            self.item_len += 1;
        }
    }

    /// Releases the previous item.
    #[inline(always)]
    pub fn release(&mut self) {
        for ob in &self.item[..self.item_len] {
            unsafe { crate::ffi::Py_DECREF(*ob) };
        }
        self.item_len = 0;
    }
}

#[cfg(Py_GIL_DISABLED)]
impl Drop for HeldRefs {
    fn drop(&mut self) {
        self.release();
        for ob in self.kept.drain(..) {
            unsafe {
                crate::ffi::Py_DECREF(ob);
            }
        }
    }
}

#[cfg(Py_GIL_DISABLED)]
#[inline(always)]
fn is_lock_free_leaf(ob: *mut PyObject) -> bool {
    use crate::typeref::{BOOL_TYPE, FLOAT_TYPE, INT_TYPE, NONE_TYPE, STR_TYPE};
    unsafe {
        let ob_type = crate::ffi::PyObject_Type(ob);
        ob_type == INT_TYPE
            || ob_type == FLOAT_TYPE
            || ob_type == BOOL_TYPE
            || ob_type == NONE_TYPE
            || (ob_type == STR_TYPE && crate::ffi::PyStrRef::from_ptr_unchecked(ob).has_utf8())
    }
}

/// Whether `ty`'s dict contains `key`. Every thread shares the type dict, so
/// looking it up takes references other threads contend on; the answer is
/// memoized per thread until the type's version tag changes, which CPython
/// does whenever the type is modified.
#[cfg(Py_GIL_DISABLED)]
pub(crate) fn type_dict_contains(ty: &PyTypeRef, key: PyStrRef) -> bool {
    use core::cell::Cell;

    thread_local! {
        static MEMO: [Cell<(usize, usize, u32, bool)>; 8] =
            const { [const { Cell::new((0, 0, 0, false)) }; 8] };
    }

    let tag = ty.version_tag();
    let ty_addr = ty.as_ptr().addr();
    let key_addr = key.as_ptr().addr();
    let slot = ((ty_addr >> 4) ^ (key_addr >> 3)) & 7;
    if tag != 0
        && let Some(found) = MEMO.with(|memo| {
            let (t, k, v, found) = memo[slot].get();
            (t == ty_addr && k == key_addr && v == tag).then_some(found)
        })
    {
        return found;
    }

    let found = ty.dict_contains(key);
    if tag != 0 {
        MEMO.with(|memo| memo[slot].set((ty_addr, key_addr, tag, found)));
    }
    found
}
