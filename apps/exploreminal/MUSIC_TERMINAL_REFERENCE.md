# Music Terminal Reference

Music Terminal is a design reference, not an Exploreminal dependency. Its terminal portability is primarily provided by Textual and Rich; Exploreminal adapts the resulting engineering techniques at its own application boundaries.

| Music Terminal technique | Why it is useful | Exploreminal adaptation | Owner |
| --- | --- | --- | --- |
| Textual normalizes key, click, focus, and resize events before widgets consume them. | UI behavior is independent of terminal escape protocols and input devices. | Terminal adapters emit `InputEvent`; explorer components consume only normalized key, pointer, touch, scroll, drag, and resize events. | Exploreminal Input |
| `VolumeSlider` gives keyboard and click input the same state-changing method. | Mouse and keyboard behavior cannot drift apart. | Selection and activation commands are shared by keyboard, mouse, and touch mappings. | Exploreminal Explorer |
| `AnimatedGif` debounces resize, rejects stale render sizes, and bounds decoded dimensions. | Resize bursts do not cause repeated expensive work or accept obsolete frames. | Layout invalidates immediately; expensive icon/preview work is coalesced, size-bounded, generation-tagged, and cached. | Exploreminal UI / Media |
| Animated media work runs in one exclusive worker and returns to the app thread. | Decoding cannot block interaction or race UI mutation. | Future preview providers return immutable RGBA frames; the main loop owns UI state and requests rendering through TRend. | Exploreminal Media |
| Widgets pause timers when hidden and refresh only when state advances. | Low-powered systems avoid invisible work and unnecessary redraws. | No directory polling; refresh is event-driven, animation clocks stop when hidden, and TRend presents changed cells incrementally. | Exploreminal lifecycle / TRend presentation |
| Application teardown closes audio, analyzer, and beat worker resources. | Terminal apps need explicit lifecycle ownership. | A terminal session guard will restore raw mode, mouse capture, cursor visibility, and screen state on normal exit or unwind. | Exploreminal terminal adapter |
| GIF rendering uses paired vertical pixels as colored half-block cells with transparent fallback. | RGBA imagery retains useful resolution in terminal cells. | Icons and previews remain RGBA assets and use TRend's existing `Renderer`; Exploreminal does not duplicate cell conversion. | TRend |
| Textual layout and widget sizes drive rendering rather than fixed terminal assumptions. | The same controls remain usable at different viewport sizes. | A deterministic layout model chooses full, compact, and minimal arrangements from terminal dimensions. | Exploreminal UI |

## Scope Decision

Textual itself is not introduced because Exploreminal is Rust-native and TRend already owns rendering. A small terminal adapter may use a focused cross-platform input crate, but protocol details must not leak into explorer state or components. Touch support is capability-dependent: terminals commonly encode touch as mouse-style pointer events, so the adapter preserves an explicit source when the protocol exposes one and otherwise reports `Unknown` rather than claiming native touch detection.