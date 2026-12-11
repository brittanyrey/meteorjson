# SPDX-License-Identifier: (Apache-2.0 OR MIT)

import sys
import threading
import time

import pytest

import meteorjson

from .util import IS_FREETHREADING


def _race(mutate, serialize, seconds=0.5):
    stop = threading.Event()
    errors = []

    def reader():
        while not stop.is_set():
            try:
                serialize()
            except Exception as exc:
                errors.append(exc)
                stop.set()

    def writer():
        i = 0
        while not stop.is_set():
            mutate(i)
            i += 1

    threads = [threading.Thread(target=reader) for _ in range(4)]
    threads.append(threading.Thread(target=writer))
    for t in threads:
        t.start()
    time.sleep(seconds)
    stop.set()
    for t in threads:
        t.join()
    assert not errors, errors[0]


def _text(i):
    # Non-ASCII, so dumps() asks CPython for the UTF-8 form.
    return "é" * 40 + str(i)


class TestFreeThreading:
    def test_fragment_refcount(self):
        fragment, other = meteorjson.Fragment(b"1"), object()
        assert sys.getrefcount(fragment) == sys.getrefcount(other)

    def test_dumps_list_mutated_concurrently(self):
        shared = [_text(i) for i in range(64)]

        def mutate(i):
            shared.append({"k": [_text(i)]})
            if len(shared) > 256:
                del shared[:128]

        _race(mutate, lambda: meteorjson.dumps(shared))

    @pytest.mark.parametrize(
        "option", [0, meteorjson.OPT_SORT_KEYS, meteorjson.OPT_NON_STR_KEYS]
    )
    def test_dumps_dict_mutated_concurrently(self, option):
        shared = {_text(i): [_text(i)] for i in range(64)}

        def mutate(i):
            shared[_text(i % 512)] = [_text(i)]
            shared.pop(_text((i * 7) % 512), None)

        _race(mutate, lambda: meteorjson.dumps(shared, option=option))

    @pytest.mark.skipif(
        not IS_FREETHREADING, reason="GIL builds still borrow container items"
    )
    def test_default_clears_container(self):
        lst = [object()] + [_text(i) for i in range(100)]
        assert meteorjson.dumps(lst, default=lambda _: lst.clear()) == b"[null]"
        d = {"a": object(), **{str(i): _text(i) for i in range(100)}}
        assert meteorjson.dumps(d, default=lambda _: d.clear()) == b'{"a":null}'

    def test_loads_bytearray_resized_concurrently(self):
        doc = meteorjson.dumps([_text(i) for i in range(64)])
        shared = bytearray(doc)

        def mutate(i):
            try:
                shared[:] = doc if i % 2 else doc[: i % len(doc)]
            except BufferError:
                pass

        def parse():
            try:
                meteorjson.loads(shared)
            except meteorjson.JSONDecodeError:
                pass

        _race(mutate, parse)
