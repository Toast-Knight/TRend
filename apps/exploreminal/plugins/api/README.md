# exploreminal-plugin

The interface ExploreMinal plug-ins implement:

- `ModelPlugin` opens model files as a `ModelDocument`: a `trend_3d::Mesh` and the options the viewer
  shows (skins, parts, body groups and so on);
- `ArchivePlugin` unpacks archives so they can be browsed like folders.

A plug-in is a crate with a `register(&mut Plugins)` function. A program that wants it depends on
ExploreMinal and the plug-in, and starts like this:

```rust
fn main() -> Result<(), Box<dyn std::error::Error>> {
    exploreminal::plugins::install(my_plugin::register);
    exploreminal::app::run()
}
```
