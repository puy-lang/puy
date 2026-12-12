(*! puy
# The contents of inline metadata are E2513, as in `puy.toml`
toolchain = "0.1"
edition = 2027

[dependencies]
"@acme/a" = { tag = "v1" }
"@acme/b" = { workspace = true }

[runtime]
log-level = "loud"
stdout-buffering = 1

[executable]
name = "x"
*)
WriteLn(1);
