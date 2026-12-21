# Game Development

## The landscape

Versions from `cargo info` on 2026-12-13; *used here* means compiled and tested in this repository, otherwise listed for orientation only.

| Crate | Version | Kind | Status |
|---|---|---|---|
| `bevy` | 0.20.1 (MSRV 1.97.1) | Data-driven engine built on an ECS; rendering, audio, input, assets | orientation |
| `macroquad` | 0.4.16 | Simple immediate-mode 2-D/3-D game library | orientation |
| `hecs` | 0.11.2 | Standalone ECS library | orientation |

Bevy releases break APIs between minor versions (pre-1.0), so pin versions and plan upgrades. Its
large dependency tree means long first builds; use dynamic linking (`bevy/dynamic_linking`) and
`opt-level = 1` for dependencies in development. None of these were built in this repository:
`examples/game-loop` shows the core ideas without an engine.

## Core architecture: `examples/game-loop`

**Fixed timestep.** Simulate in constant steps (e.g. 1/60 s) whatever the frame rate. Physics then
behaves the same on a 30 Hz laptop and a 240 Hz monitor, and replays and networking stay
deterministic. Rendering interpolates between the last two states using `alpha`:

```rust,ignore
{{#include ../../examples/game-loop/src/lib.rs:fixed_step}}
```

**Data-oriented world.** Components in dense arrays, systems as functions over them. This is what
an ECS generalizes, and it's what the borrow checker likes: systems borrow exactly the component
arrays they use:

```rust,ignore
{{#include ../../examples/game-loop/src/lib.rs:world}}
```

The test `simulation_is_identical_at_any_frame_rate` runs 10 s of game time with 62.5 fps, 250 fps
and irregular frames and asserts **bit-identical** final states. Another test checks the cap that
prevents the "spiral of death" after a long stall.

## Engineering rules

1. Fixed-timestep simulation, variable-rate rendering with interpolation.
2. Deterministic simulation: fixed system order, seeded RNG, no wall-clock reads inside updates,
   and care with floats across platforms if you need cross-machine lockstep.
3. No allocation in the per-frame hot path: preallocate and reuse buffers.
4. Profile frames (Tracy integration exists for Bevy) rather than guessing.
5. Keep game rules in plain Rust modules testable without a window, as in the test above.
