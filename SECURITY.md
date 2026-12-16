# Security Policy

We take security seriously. If you find a security bug, please reach out privately using Github's Security Tab.

Please include a minimal working example against an unmodified checkout.

## Context

meteorjson processes untrusted JSON and serializes application-provided Python
objects. Its security boundary is between untrusted data and the Python process
using the library. It does not provide isolation from Python code executing in
that process.

## Unsupported builds

Free-threaded Python builds (`Py_GIL_DISABLED`) are unsupported and excluded from
the security guarantees in this policy.

## Attacker capabilities and security goals

An attacker may control the contents of JSON passed to `loads`. An attacker may also control values that an application passes to `dumps`.

Within the usage conditions below, these inputs must not cause memory corruption,
access to unrelated process memory, or interpreter crashes. Persistent resource
leaks caused by processing and releasing inputs are also within scope.

meteorjson does not impose application-wide limits on request sizes, request
rates, or retained results. Applications must set appropriate resource limits.

## Application-controlled execution

Applications are responsible for the Python code and native extensions they load,
the callbacks they register, and the implementations of custom objects they
serialize.

Using a callback or custom object is not itself outside scope. Callbacks that
return serialization values or raise exceptions remain supported, provided they
respect the conditions below.

## Stable inputs during serialization

Applications must keep the object graph being serialized stable for the duration
of `dumps`. In particular:

- Callbacks, getters, descriptors, and finalizers must not structurally mutate
  containers being traversed or remove their references to objects needed by the
  active traversal.
- Dataclass field mappings and field metadata must not be replaced, cleared, or
  otherwise modified during their serialization.
- Native array exporters must provide valid interfaces and keep the backing data
  and metadata valid and stable throughout serialization. An interface getter
  must not invalidate that storage during lookup.
- Other threads must not mutate the input graph or its backing storage during
  serialization. Applications must coordinate access to shared mutable inputs.

Mutation that violates these conditions is unsupported and outside the security
guarantee.

## Stable input buffers during parsing

An attacker may control the contents of a JSON input, but the application must
keep its buffer valid and unchanged for the duration of `loads`.
