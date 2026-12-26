# Why this copy exists

iced_winit 0.14.1 with four edits, all in `iced_winit.patch` beside this file:

1. the `window::Action::Resize` arm in `src/lib.rs`, the reason for the copy;
2. `sysinfo` 0.33 → 0.36 in `Cargo.toml`;
3. `System::physical_core_count()` as an associated function in
   `system_information`, which 0.36 needs;
4. `deprecated = "allow"` in `Cargo.toml`: a local crate gets no `--cap-lints`,
   and CI builds with `-D warnings`.

On Wayland `request_inner_size` applies the size at once and returns it, and by
winit's contract no `Resized` follows. iced discarded that answer, so its layout,
hit testing and surface stayed at the old size while the compositor stretched the
buffer over the new one: clicks landed up to about 25 px off, until a manual
resize (issue #14, KDE Plasma with fractional scaling). egui fixed the same winit
behaviour the same way, emilk/egui#4211.

The `sysinfo` bump makes the build carry the one `sysinfo` core already uses
instead of two.

Delete this directory and the `[patch.crates-io]` entry once an iced release
carries the fix. On an iced upgrade before that, copy the new crate here and
apply the patch (`patch -p1 < iced_winit.patch` inside the new copy).
