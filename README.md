# StackScope

A VS Code extension for visualizing native stack frames. Written in Rust with a lightweight JavaScript frontend.

## Features

- Stack offsets and variable sizes
- Local variables, arrays and struct members
- Saved registers and return addresses
- DWARF/CFI-based analysis
- C, C++ and Rust support

## Usage

1. Run `StackScope: Build Rust Engine` from the command palette.
2. Compile your program with debug symbols.
3. Run `StackScope: Select Executable and Open`.

For C programs:

```bash
gcc -g -O0 -fno-omit-frame-pointer main.c -o main
```

Currently supports Linux x86-64 ELF binaries. Rust/Cargo is required to build the engine.

StackScope performs static analysis, not live memory inspection.
# Visual Studio Marketplace Link
https://marketplace.visualstudio.com/items?itemName=LeonPelzmann.stackscope-rust
## License

MIT
