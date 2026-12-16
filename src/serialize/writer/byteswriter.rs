// SPDX-License-Identifier: MPL-2.0
// Copyright ijl (2020-2026)

use super::jsonwriter::JsonWriter;
use crate::ffi::{PyBytes_FromStringAndSize, PyObject};
use crate::serialize::SerializeError;
use crate::util::usize_to_isize;
use core::ptr::NonNull;

#[cfg(CPython)]
const BUFFER_LENGTH: usize = 4096 - core::mem::size_of::<crate::ffi::PyBytesObject>();

#[cfg(not(CPython))]
const BUFFER_LENGTH: usize = 4096;

const OVERALLOCATION: usize = 64;
const MINIMUM_RESERVE: usize = OVERALLOCATION * 2;
const MAX_CAPACITY: usize = (isize::MAX as usize) - 1;

#[inline(always)]
fn needs_escape(byte: u8) -> bool {
    byte < 0x20 || byte == b'"' || byte == b'\\'
}

#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
#[inline(never)]
#[expect(
    clippy::cast_ptr_alignment,
    reason = "AVX2 loadu and storeu accept unaligned byte pointers"
)]
/// Copies at most src.len() bytes; dst must have that capacity. Bytes after
/// the returned escape offset may have been copied and must be overwritten.
unsafe fn copy_safe_run_avx2(dst: *mut u8, src: &[u8]) -> usize {
    use core::arch::x86_64::*;

    unsafe {
        let quote = _mm256_set1_epi8(b'"'.cast_signed());
        let slash = _mm256_set1_epi8(b'\\'.cast_signed());
        let high_bits = _mm256_set1_epi8(-32);
        let zero = _mm256_setzero_si256();
        let mut offset = 0;
        while offset + 32 <= src.len() {
            let value = _mm256_loadu_si256(src.as_ptr().add(offset).cast::<__m256i>());
            _mm256_storeu_si256(dst.add(offset).cast::<__m256i>(), value);
            let control = _mm256_cmpeq_epi8(_mm256_and_si256(value, high_bits), zero);
            let escaped = _mm256_or_si256(
                _mm256_or_si256(
                    _mm256_cmpeq_epi8(value, quote),
                    _mm256_cmpeq_epi8(value, slash),
                ),
                control,
            );
            let mask = _mm256_movemask_epi8(escaped).cast_unsigned();
            if mask != 0 {
                return offset + mask.trailing_zeros() as usize;
            }
            offset += 32;
        }
        while offset < src.len() {
            let byte = src[offset];
            dst.add(offset).write(byte);
            if needs_escape(byte) {
                return offset;
            }
            offset += 1;
        }
        offset
    }
}

#[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
#[inline(never)]
#[cfg_attr(
    target_arch = "x86_64",
    expect(
        clippy::cast_ptr_alignment,
        reason = "SSE2 loadu and storeu accept unaligned byte pointers"
    )
)]
/// Copies at most src.len() bytes; dst must have that capacity. Bytes after
/// the returned escape offset may have been copied and must be overwritten.
unsafe fn copy_safe_run(dst: *mut u8, src: &[u8]) -> usize {
    unsafe {
        #[cfg(target_arch = "x86_64")]
        if std::is_x86_feature_detected!("avx2") {
            return copy_safe_run_avx2(dst, src);
        }
        let mut offset = 0;

        #[cfg(target_arch = "x86_64")]
        {
            use core::arch::x86_64::*;
            let quote = _mm_set1_epi8(b'"'.cast_signed());
            let slash = _mm_set1_epi8(b'\\'.cast_signed());
            let high_bits = _mm_set1_epi8(-32);
            let zero = _mm_setzero_si128();
            while offset + 16 <= src.len() {
                let value = _mm_loadu_si128(src.as_ptr().add(offset).cast::<__m128i>());
                _mm_storeu_si128(dst.add(offset).cast::<__m128i>(), value);
                let control = _mm_cmpeq_epi8(_mm_and_si128(value, high_bits), zero);
                let escaped = _mm_or_si128(
                    _mm_or_si128(_mm_cmpeq_epi8(value, quote), _mm_cmpeq_epi8(value, slash)),
                    control,
                );
                let mask = _mm_movemask_epi8(escaped).cast_unsigned();
                if mask != 0 {
                    return offset + mask.trailing_zeros() as usize;
                }
                offset += 16;
            }
        }

        #[cfg(target_arch = "aarch64")]
        {
            use core::arch::aarch64::*;
            let quote = vdupq_n_u8(b'"');
            let slash = vdupq_n_u8(b'\\');
            let space = vdupq_n_u8(0x20);
            while offset + 16 <= src.len() {
                let value = vld1q_u8(src.as_ptr().add(offset));
                vst1q_u8(dst.add(offset), value);
                let escaped = vorrq_u8(
                    vorrq_u8(vceqq_u8(value, quote), vceqq_u8(value, slash)),
                    vcltq_u8(value, space),
                );
                if vmaxvq_u8(escaped) != 0 {
                    for index in 0..16 {
                        if needs_escape(src[offset + index]) {
                            return offset + index;
                        }
                    }
                }
                offset += 16;
            }
        }

        while offset < src.len() {
            let byte = src[offset];
            dst.add(offset).write(byte);
            if needs_escape(byte) {
                return offset;
            }
            offset += 1;
        }
        offset
    }
}

pub(crate) struct BytesWriter {
    #[cfg(CPython)]
    bytes: *mut crate::ffi::PyBytesObject,
    #[cfg(not(CPython))]
    bytes: *mut u8,
    cap: usize,
    len: usize,
    indent: usize,
}

impl BytesWriter {
    #[inline]
    pub fn new() -> Result<Self, SerializeError> {
        let writer = BytesWriter {
            cap: BUFFER_LENGTH,
            len: 0,
            indent: 0,
            #[cfg(CPython)]
            bytes: unsafe {
                PyBytes_FromStringAndSize(core::ptr::null_mut(), usize_to_isize(BUFFER_LENGTH))
                    .cast::<crate::ffi::PyBytesObject>()
            },
            #[cfg(not(CPython))]
            bytes: unsafe { crate::ffi::PyMem_Malloc(BUFFER_LENGTH).cast::<u8>() },
        };
        if writer.bytes.is_null() {
            return Err(SerializeError::AllocationFailed);
        }
        Ok(writer)
    }

    // `self.bytes` is null after any of the release paths below, and both
    // Py_XDECREF and PyMem_Free are no-ops on null, so releasing twice is safe.
    #[cfg(CPython)]
    pub fn abort(&mut self) {
        unsafe {
            crate::ffi::Py_XDECREF(self.bytes.cast::<PyObject>());
        }
        self.bytes = core::ptr::null_mut();
    }

    #[cfg(not(CPython))]
    pub fn abort(&mut self) {
        unsafe {
            crate::ffi::PyMem_Free(self.bytes.cast::<core::ffi::c_void>());
        }
        self.bytes = core::ptr::null_mut();
    }

    fn append_and_terminate(&mut self, append: bool) -> Result<(), SerializeError> {
        if append {
            self.reserve(1)?;
            unsafe {
                core::ptr::write(self.buffer_ptr(), b'\n');
            }
            self.len += 1;
        }
        // CPython allocates an extra byte for the NUL terminator.
        #[cfg(CPython)]
        unsafe {
            core::ptr::write(self.buffer_ptr(), 0);
        }
        Ok(())
    }

    #[cfg(CPython)]
    #[inline]
    pub fn finish(&mut self, append: bool) -> Result<NonNull<PyObject>, SerializeError> {
        self.append_and_terminate(append)?;
        // Resize before changing Py_SIZE so CPython actually releases excess capacity.
        self.resize(self.len)?;
        Ok(unsafe { NonNull::new_unchecked(self.bytes.cast::<PyObject>()) })
    }

    #[cfg(not(CPython))]
    #[inline]
    pub fn finish(&mut self, append: bool) -> Result<NonNull<PyObject>, SerializeError> {
        self.append_and_terminate(append)?;
        unsafe {
            let bytes = PyBytes_FromStringAndSize(
                self.bytes.cast::<i8>().cast_const(),
                usize_to_isize(self.len),
            );
            let bytes = NonNull::new(bytes).ok_or(SerializeError::AllocationFailed)?;
            crate::ffi::PyMem_Free(self.bytes.cast::<core::ffi::c_void>());
            self.bytes = core::ptr::null_mut();
            Ok(bytes)
        }
    }

    #[cfg(CPython)]
    #[inline]
    const fn buffer_ptr(&self) -> *mut u8 {
        unsafe { (&raw mut (*self.bytes).ob_sval).cast::<u8>().add(self.len) }
    }

    #[cfg(not(CPython))]
    #[inline]
    const fn buffer_ptr(&self) -> *mut u8 {
        debug_assert!(!self.bytes.is_null());
        unsafe { self.bytes.add(self.len) }
    }

    #[cfg(CPython)]
    #[inline]
    pub fn resize(&mut self, len: usize) -> Result<(), SerializeError> {
        let result = unsafe {
            crate::ffi::_PyBytes_Resize(
                (&raw mut self.bytes).cast::<*mut PyObject>(),
                usize_to_isize(len),
            )
        };
        if result != 0 {
            return Err(SerializeError::AllocationFailed);
        }
        self.cap = len;
        Ok(())
    }

    #[cfg(not(CPython))]
    #[inline]
    pub fn resize(&mut self, len: usize) -> Result<(), SerializeError> {
        let bytes = unsafe {
            crate::ffi::PyMem_Realloc(self.bytes.cast::<core::ffi::c_void>(), len).cast::<u8>()
        };
        if bytes.is_null() {
            return Err(SerializeError::AllocationFailed);
        }
        self.bytes = bytes;
        self.cap = len;
        Ok(())
    }

    #[inline(never)]
    fn grow(&mut self, len: usize) -> Result<(), SerializeError> {
        if len >= MAX_CAPACITY {
            return Err(SerializeError::OutputTooLarge);
        }
        let mut cap = self.cap;
        while len >= cap {
            cap = cap.saturating_mul(2).min(MAX_CAPACITY);
        }
        self.resize(cap)
    }

    #[cfg(feature = "inline_int")]
    #[inline]
    pub fn put_bool(&mut self, val: bool) {
        debug_assert!(self.cap.saturating_sub(self.len) > 8);
        unsafe {
            const TRUE: (u64, usize) = (u64::from_ne_bytes(*b"true0000"), 4);
            const FALSE: (u64, usize) = (u64::from_ne_bytes(*b"false000"), 5);
            let (pattern, len) = core::hint::select_unpredictable(val, TRUE, FALSE);
            #[allow(clippy::cast_ptr_alignment)]
            core::ptr::write_unaligned(self.buffer_ptr().cast::<u64>(), pattern);
            self.advance_mut(len);
        }
    }

    #[cfg(not(feature = "inline_int"))]
    #[inline]
    pub fn put_bool(&mut self, val: bool) {
        debug_assert!(self.cap.saturating_sub(self.len) > 8);
        self.put_slice(core::hint::select_unpredictable(val, b"true", b"false"));
    }

    #[inline(always)]
    pub fn indent(&mut self) {
        self.indent += INDENT;
    }

    #[inline(always)]
    pub fn dedent(&mut self) {
        self.indent -= INDENT;
    }

    #[inline(always)]
    pub fn put_indent(&mut self) {
        self.put_bytes(b' ', self.indent);
    }

    /// Secures capacity for `len` more bytes, growing the buffer if needed.
    ///
    /// Inherent rather than part of `JsonWriter` so that the fixed-size writers
    /// cannot be asked to grow; see the trait's documentation.
    #[inline(always)]
    pub fn reserve(&mut self, len: usize) -> Result<(), SerializeError> {
        if len >= self.cap.saturating_sub(self.len) {
            cold_path!();
            self.grow(self.len.saturating_add(len))?;
        }
        Ok(())
    }

    #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
    #[inline(never)]
    fn write_large_streaming_str(&mut self, value: &str) -> Result<(), SerializeError> {
        let bytes = value.as_bytes();
        self.resize(self.len + bytes.len() + 2 * MINIMUM_RESERVE)?;
        unsafe {
            self.buffer_ptr().write(b'"');
        }
        self.len += 1;

        let mut offset = 0;
        while offset < bytes.len() {
            // Cover the entire remaining input before the SIMD copy, including
            // bytes it may write beyond the first escape in a vector.
            self.reserve(bytes.len() - offset + MINIMUM_RESERVE)?;
            let copied = unsafe { copy_safe_run(self.buffer_ptr(), &bytes[offset..]) };
            self.len += copied;
            offset += copied;
            if offset == bytes.len() {
                break;
            }

            self.reserve(8 + MINIMUM_RESERVE)?;
            let byte = bytes[offset];
            if !needs_escape(byte) {
                return Err(SerializeError::InvalidStr);
            }
            let Some(entry) = super::str::escape::QUOTE_TAB.get(byte as usize) else {
                return Err(SerializeError::InvalidStr);
            };
            unsafe {
                core::ptr::copy_nonoverlapping(entry.as_ptr(), self.buffer_ptr(), 8);
            }
            self.len += entry[7] as usize;
            offset += 1;
        }
        self.reserve_minimum()?;
        self.put_u8(b'"');
        Ok(())
    }

    #[inline(always)]
    pub fn write_escaped_str(&mut self, value: &str) -> Result<(), SerializeError> {
        let len = value.len();
        let max_escaped_reservation = len.saturating_mul(8).saturating_add(32);
        if len < 1024 * 1024
            || len <= self.cap
            || self.len.saturating_add(max_escaped_reservation) >= MAX_CAPACITY
            || value.as_bytes()[..4096].iter().copied().any(needs_escape)
        {
            self.reserve(max_escaped_reservation)?;
            self.len += super::format_escaped_str(self, value);
            return Ok(());
        }

        #[cfg(any(target_arch = "x86_64", target_arch = "aarch64"))]
        {
            self.write_large_streaming_str(value)
        }

        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            if value.as_bytes().chunks(256).any(|block| {
                block.iter().copied().fold(false, |found, byte| {
                    found | (byte < 0x20) | (byte == b'"') | (byte == b'\\')
                })
            }) {
                self.reserve(max_escaped_reservation)?;
            } else {
                self.resize(self.len + len + 2 * MINIMUM_RESERVE)?;
            }
            self.len += super::format_escaped_str(self, value);
            Ok(())
        }
    }

    #[inline]
    pub fn reserve_minimum(&mut self) -> Result<(), SerializeError> {
        self.reserve(MINIMUM_RESERVE)
    }
}

const INDENT: usize = 2;

unsafe impl JsonWriter for BytesWriter {
    #[inline]
    fn as_mut_buffer_ptr(&mut self) -> *mut u8 {
        self.buffer_ptr()
    }

    #[inline]
    unsafe fn advance_mut(&mut self, cnt: usize) {
        self.len += cnt;
    }

    #[inline]
    fn remaining_mut(&self) -> usize {
        self.cap.saturating_sub(self.len)
    }

    #[inline]
    fn put_u8(&mut self, value: u8) {
        debug_assert!(self.remaining_mut() > 8);
        unsafe {
            core::ptr::write(self.buffer_ptr(), value);
            self.advance_mut(1);
        }
    }

    #[inline]
    fn put_bytes(&mut self, val: u8, cnt: usize) {
        debug_assert!(self.remaining_mut() > cnt);
        debug_assert!(self.remaining_mut() > 8);
        unsafe {
            core::ptr::write_bytes(self.buffer_ptr(), val, cnt);
            self.advance_mut(cnt);
        };
    }

    #[inline]
    fn put_slice(&mut self, src: &[u8]) {
        let len = src.len();
        debug_assert!(self.remaining_mut() > len);
        debug_assert!(self.remaining_mut() > 8);
        unsafe {
            core::ptr::copy_nonoverlapping(src.as_ptr(), self.buffer_ptr(), len);
            self.advance_mut(len);
        }
    }

    fn quote(&mut self) {
        self.put_u8(b'"');
    }

    #[cfg(feature = "inline_int")]
    #[inline]
    fn put_null(&mut self) {
        debug_assert!(self.cap.saturating_sub(self.len) > 8);
        unsafe {
            const VAL: u32 = u32::from_ne_bytes(*b"null");
            #[allow(clippy::cast_ptr_alignment)]
            core::ptr::write_unaligned(self.buffer_ptr().cast::<u32>(), VAL);
            self.advance_mut(4);
        }
    }

    #[cfg(not(feature = "inline_int"))]
    #[inline]
    fn put_null(&mut self) {
        debug_assert!(self.cap.saturating_sub(self.len) > 8);
        self.put_slice(b"null");
    }
}

pub(crate) trait WriteFormatter {
    /// Indentation this formatter adds to every item of a container.
    ///
    /// `array_open`/`map_open` apply it, but they run *after*
    /// `reserve_array`/`reserve_map`, so the reservations add it themselves
    /// rather than reading the not-yet-incremented `writer.indent`.
    const ITEM_INDENT: usize;

    fn array_open(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    fn array_close(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    fn map_open(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    fn map_key_value_separator(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    fn map_close(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    fn item_separator(writer: &mut BytesWriter) -> Result<(), SerializeError>;

    /// Bytes a container of `num_items` items needs, including its own
    /// delimiters, separators and indentation.
    ///
    /// Typed arrays pass the exact maximum JSON width of one item, excluding
    /// separators, which makes the result a sufficient bound for the whole
    /// array on its own. Python containers pass an estimate instead and reserve
    /// each value again as they write it.
    #[inline]
    fn container_width(writer: &BytesWriter, num_items: usize, max_item_width: usize) -> usize {
        // Open/close indent the items one level deeper than the current indent.
        let indent = writer.indent.saturating_add(Self::ITEM_INDENT);
        // Per item: its value, the indent it sits at, and a separator.
        let item_width = max_item_width.saturating_add(indent).saturating_add(4);
        // Base: the open and close delimiters, each on its own indented line.
        OVERALLOCATION
            .saturating_add(indent.saturating_mul(2))
            .saturating_add(num_items.saturating_mul(item_width))
    }

    #[inline]
    fn reserve_array(
        writer: &mut BytesWriter,
        num_items: usize,
        max_item_width: usize,
    ) -> Result<(), SerializeError> {
        let width = Self::container_width(writer, num_items, max_item_width);
        writer.reserve(width)
    }

    /// As `reserve_array`, doubled: a map writes a key and a value per item.
    #[inline]
    fn reserve_map(
        writer: &mut BytesWriter,
        num_items: usize,
        max_item_width: usize,
    ) -> Result<(), SerializeError> {
        let width = Self::container_width(writer, num_items, max_item_width);
        writer.reserve(width.saturating_mul(2))
    }
}

#[derive(Clone)]
pub(crate) struct CompactFormatter;

impl WriteFormatter for CompactFormatter {
    const ITEM_INDENT: usize = 0;

    #[inline]
    fn array_open(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b'[');
        Ok(())
    }

    #[inline]
    fn array_close(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b']');
        Ok(())
    }

    #[inline]
    fn map_open(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b'{');
        Ok(())
    }

    #[inline]
    fn map_key_value_separator(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b':');
        Ok(())
    }

    #[inline]
    fn map_close(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b'}');
        Ok(())
    }

    #[inline]
    fn item_separator(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_u8(b',');
        Ok(())
    }
}

#[derive(Clone)]
pub(crate) struct IndentFormatter;

impl WriteFormatter for IndentFormatter {
    const ITEM_INDENT: usize = INDENT;

    #[inline]
    fn array_open(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.indent();
        writer.reserve(OVERALLOCATION.saturating_add(writer.indent))?;
        writer.put_u8(b'[');
        writer.put_u8(b'\n');
        writer.put_indent();
        Ok(())
    }

    #[inline]
    fn array_close(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.dedent();
        writer.reserve(OVERALLOCATION.saturating_add(writer.indent))?;
        writer.put_u8(b'\n');
        writer.put_indent();
        writer.put_u8(b']');
        Ok(())
    }

    #[inline]
    fn map_open(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.indent();
        writer.reserve(OVERALLOCATION.saturating_add(writer.indent))?;
        writer.put_u8(b'{');
        writer.put_u8(b'\n');
        writer.put_indent();
        Ok(())
    }

    #[inline]
    fn map_key_value_separator(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve_minimum()?;
        writer.put_slice(b": ");
        Ok(())
    }

    #[inline]
    fn map_close(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.dedent();
        writer.reserve(OVERALLOCATION.saturating_add(writer.indent))?;
        writer.put_u8(b'\n');
        writer.put_indent();
        writer.put_u8(b'}');
        Ok(())
    }

    #[inline]
    fn item_separator(writer: &mut BytesWriter) -> Result<(), SerializeError> {
        writer.reserve(OVERALLOCATION.saturating_add(writer.indent))?;
        writer.put_slice(b",\n");
        writer.put_indent();
        Ok(())
    }
}
