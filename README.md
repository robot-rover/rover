# Rover Language

## Features

- Compile time type and dimension generics, similar to C++ templates.
  - % Also support for the `dyn` keyword for runtime dynamic typing. Compiling
    with `dyn` creates an interface that compatible types are compiled against.
  - % Can also create an explicit `interface` that can be specified for clearer
    documentation / compile messages.
- `tuple` are relational and columnar. You can select a subset of their fields,
  all fields are public, and types are not distinct (matching field types means
  matching type)
- Slicing rules
  - `.` is an elided dimension in a type, or a new dimension in a slice (like
    numpy's np.newaxis)
  - `:` is a range, with optionally elided start and end
- % `object` has private fields by default and inheritance.
- `throw` / `catch` errors.
  - % Compiler infers possible errors, ensures all are caught or documented
    thrown
- `enum` variants can have fields, and variants can be refered to as their own
  unique types.
- Since `tuple` types have structural equality, you can construct a new value
  of any type by using an anonymous structural literal.
- Calling a scalar or less dimensional function on a multidimensional value
  automatically vectorizes the call.
- Nim style UFCS
- `func` means no side effects, io, or global state. `proc` is the alternative.
- `const` allows compile time introspection of types.
- `&` means a type is indirected by RefCounted pointer

**%** Means low priority / implement later.
