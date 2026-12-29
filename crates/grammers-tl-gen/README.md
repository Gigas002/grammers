# grammers-tl-gen

This library generates Rust code from parsed [Type Language] definitions. It is
meant to be used by build scripts: `grammers-tl-types` uses it, together with
`grammers-tl-parser`, to generate the types and functions of Telegram's API.

`generate_rust_code` writes the `struct`, `enum`, and functions modules to the
given `Outputs`. The `Config` selects which traits are implemented.

[Type Language]: https://core.telegram.org/mtproto/TL
