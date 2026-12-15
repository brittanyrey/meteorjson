// SPDX-License-Identifier: MPL-2.0
// Copyright ijl (2026)

use crate::ffi::{BorrowedPyRef, PyDictRef, PyObject};

pub(crate) struct PyDictIterator {
    ob: PyDictRef,
    idx: usize,
    len: usize,
    pos: isize,
    next_key: *mut PyObject,
    next_value: *mut PyObject,
    #[cfg(Py_GIL_DISABLED)]
    held: crate::ffi::HeldRefs,
}

impl PyDictIterator {
    #[inline]
    pub fn from_dict(ob: PyDictRef) -> Self {
        let len = ob.len();
        Self {
            ob: ob,
            idx: 0,
            len: len,
            pos: 0,
            next_key: core::ptr::null_mut(),
            next_value: core::ptr::null_mut(),
            #[cfg(Py_GIL_DISABLED)]
            held: crate::ffi::HeldRefs::default(),
        }
    }

    /// Free-threaded: holds every key and value until the iterator is dropped.
    #[allow(unused_mut)]
    pub fn keep_items(mut self) -> Self {
        #[cfg(Py_GIL_DISABLED)]
        self.held.keep_all();
        self
    }

    pub fn len(&self) -> usize {
        self.len
    }
}

impl Iterator for PyDictIterator {
    type Item = (BorrowedPyRef, BorrowedPyRef);

    #[inline(always)]
    fn next(&mut self) -> Option<Self::Item> {
        #[cfg(Py_GIL_DISABLED)]
        self.held.release();
        if self.idx == self.len() {
            return None;
        }

        #[cfg_attr(not(Py_GIL_DISABLED), allow(unused_variables))]
        let found = unsafe {
            crate::ffi::PyDict_Next(
                self.ob.as_ptr(),
                &raw mut self.pos,
                &raw mut self.next_key,
                &raw mut self.next_value,
            )
        };
        // The dict may shrink while its critical section is suspended.
        #[cfg(Py_GIL_DISABLED)]
        {
            if found == 0 {
                self.idx = self.len;
                return None;
            }
            (self.next_key, self.next_value) = self.held.hold_pair(self.next_key, self.next_value);
        }

        self.idx += 1;
        Some((
            BorrowedPyRef::from_ptr(self.next_key),
            BorrowedPyRef::from_ptr(self.next_value),
        ))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = self.len();
        (len, Some(len))
    }
}

impl ExactSizeIterator for PyDictIterator {
    fn len(&self) -> usize {
        self.len()
    }
}

impl core::iter::FusedIterator for PyDictIterator {}

#[cfg(all(feature = "trusted_len", not(Py_GIL_DISABLED)))]
unsafe impl core::iter::TrustedLen for PyDictIterator {}
