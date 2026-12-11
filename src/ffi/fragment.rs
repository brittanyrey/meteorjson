// SPDX-License-Identifier: MPL-2.0
// Copyright ijl (2020-2026)

use crate::ffi::{
    Py_DECREF, Py_INCREF, Py_TPFLAGS_DEFAULT, Py_TPFLAGS_IMMUTABLETYPE, Py_tp_dealloc, Py_tp_new,
    PyErr_SetObject, PyExc_TypeError, PyObject, PyTupleRef, PyType_FromSpec, PyType_Slot,
    PyType_Spec, PyTypeObject, PyUnicode_FromStringAndSize,
};
use core::ffi::{c_char, c_void};
use core::ptr::null_mut;

#[repr(C)]
pub(crate) struct Fragment {
    ob_base: PyObject,
    pub contents: *mut PyObject,
}

#[cold]
#[inline(never)]
#[cfg_attr(feature = "optimize", optimize(size))]
fn raise_args_exception() {
    unsafe {
        let msg = "meteorjson.Fragment() takes exactly 1 positional argument";
        let err_msg =
            PyUnicode_FromStringAndSize(msg.as_ptr().cast::<c_char>(), msg.len().cast_signed());
        PyErr_SetObject(PyExc_TypeError, err_msg);
        Py_DECREF(err_msg);
    };
}

#[unsafe(no_mangle)]
#[cold]
#[cfg_attr(feature = "optimize", optimize(size))]
pub(crate) unsafe extern "C" fn meteorjson_fragment_tp_new(
    subtype: *mut PyTypeObject,
    args: *mut PyObject,
    kwds: *mut PyObject,
) -> *mut PyObject {
    unsafe {
        let argsob = PyTupleRef::from_ptr_unchecked(args);
        if argsob.len() != 1 || !kwds.is_null() {
            raise_args_exception();
            null_mut()
        } else {
            // CPython initializes the header, including the free-threaded
            // reference count fields, and holds a reference to the heap type.
            let obj = pyo3_ffi::PyType_GenericAlloc(subtype, 0);
            if !obj.is_null() {
                let contents = argsob.get(0);
                Py_INCREF(contents);
                (*obj.cast::<Fragment>()).contents = contents;
            }
            obj
        }
    }
}

#[unsafe(no_mangle)]
#[cold]
#[cfg_attr(feature = "optimize", optimize(size))]
pub(crate) unsafe extern "C" fn meteorjson_fragment_dealloc(object: *mut PyObject) {
    unsafe {
        let ob_type = crate::ffi::PyObject_Type(object);
        Py_DECREF((*object.cast::<Fragment>()).contents);
        pyo3_ffi::PyObject_Free(object.cast::<c_void>());
        Py_DECREF(ob_type.cast::<PyObject>());
    }
}

#[unsafe(no_mangle)]
#[cold]
#[cfg_attr(feature = "optimize", optimize(size))]
pub(crate) unsafe extern "C" fn meteorjson_fragmenttype_new() -> *mut PyTypeObject {
    unsafe {
        let mut slots = [
            PyType_Slot {
                slot: Py_tp_new,
                pfunc: meteorjson_fragment_tp_new as *mut c_void,
            },
            PyType_Slot {
                slot: Py_tp_dealloc,
                pfunc: meteorjson_fragment_dealloc as *mut c_void,
            },
            PyType_Slot {
                slot: 0,
                pfunc: null_mut(),
            },
        ];
        let mut spec = PyType_Spec {
            name: c"meteorjson.Fragment".as_ptr(),
            basicsize: core::mem::size_of::<Fragment>().cast_signed() as i32,
            itemsize: 0,
            flags: (Py_TPFLAGS_DEFAULT | Py_TPFLAGS_IMMUTABLETYPE) as u32,
            slots: &raw mut slots[0],
        };
        PyType_FromSpec(&raw mut spec).cast::<PyTypeObject>()
    }
}
