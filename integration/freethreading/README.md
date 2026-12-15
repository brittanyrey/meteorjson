# Free-threading stress and ThreadSanitizer

`stress.py` shares one object between threads that mutate it and threads
that call `dumps()` or `loads()` on it, one scenario per process. Without
the free-threading fixes most scenarios crash, raise, or report data races
within seconds on 3.14t.

```sh
python integration/freethreading/stress.py all 3     # every scenario
python integration/freethreading/stress.py dict 10   # one scenario
```

## ThreadSanitizer

Build a free-threaded CPython with ThreadSanitizer (clang with the
compiler-rt TSAN runtime):

```sh
CC=clang ./configure --disable-gil --with-thread-sanitizer --prefix=$PREFIX
make -j && make install
```

In a venv made from that interpreter, build meteorjson with an instrumented
standard library (nightly Rust with `rust-src`):

```sh
METEORJSON_BUILD_FREETHREADED=1 CC=clang CFLAGS=-fsanitize=thread \
RUSTFLAGS=-Zsanitizer=thread CARGO_UNSTABLE_BUILD_STD=std,panic_abort \
maturin build --release --target x86_64-unknown-linux-gnu
```

Run with CPython's suppressions:

```sh
TSAN_OPTIONS="suppressions=$CPYTHON/Tools/tsan/suppressions_free_threading.txt halt_on_error=1" \
  python integration/freethreading/stress.py all 3
```
