//! The core of a game without an engine, std only:
//!
//! - [`FixedStep`]: the fixed-timestep loop. Simulation advances in constant steps whatever the
//!   frame rate, so physics is deterministic and stable; rendering interpolates between steps.
//! - [`World`]: data-oriented storage (one `Vec` per component, "struct of arrays"), the layout
//!   ECS libraries like `bevy_ecs` and `hecs` generalize.
//!
//! Rendering and input are left out: they're what an engine or a windowing crate provides.

use std::time::Duration;

// ANCHOR: fixed_step
/// Accumulates real frame time and says how many fixed simulation steps to run.
#[derive(Debug)]
pub struct FixedStep {
    step: Duration,
    accumulator: Duration,
    max_steps: u32,
}

impl FixedStep {
    /// `step`: simulation time per update (e.g. 1/60 s). `max_steps`: cap per frame, so a long
    /// stall (debugger, window drag) doesn't trigger a "spiral of death" of catch-up work.
    #[must_use]
    pub fn new(step: Duration, max_steps: u32) -> Self {
        Self {
            step,
            accumulator: Duration::ZERO,
            max_steps: max_steps.max(1),
        }
    }

    /// Adds a frame's elapsed time; returns the number of updates to run now.
    pub fn advance(&mut self, frame: Duration) -> u32 {
        self.accumulator += frame;
        let mut steps = 0;
        while self.accumulator >= self.step && steps < self.max_steps {
            self.accumulator -= self.step;
            steps += 1;
        }
        if steps == self.max_steps && self.accumulator >= self.step {
            self.accumulator = Duration::ZERO; // drop the backlog: the game slows down instead
        }
        steps
    }

    /// How far we are between the last and the next step, in `[0, 1)`: the renderer draws
    /// `previous + (current - previous) * alpha` for smooth motion at any frame rate.
    #[must_use]
    pub fn alpha(&self) -> f64 {
        self.accumulator.as_secs_f64() / self.step.as_secs_f64()
    }
}
// ANCHOR_END: fixed_step

/// 2-D vector.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Vec2 {
    /// Horizontal.
    pub x: f64,
    /// Vertical.
    pub y: f64,
}

// ANCHOR: world
/// Entities are indices; each component is a dense `Vec`. Systems are plain functions that
/// iterate over the components they need: cache-friendly, and the borrow checker sees that
/// `positions` and `velocities` are separate borrows.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct World {
    /// Position per entity.
    pub positions: Vec<Vec2>,
    /// Velocity per entity (units per second).
    pub velocities: Vec<Vec2>,
    /// Number of wall bounces per entity.
    pub bounces: Vec<u32>,
    /// Arena size; entities bounce off its walls.
    pub arena: Vec2,
}

impl World {
    /// Spawns an entity and returns its id.
    pub fn spawn(&mut self, pos: Vec2, vel: Vec2) -> usize {
        self.positions.push(pos);
        self.velocities.push(vel);
        self.bounces.push(0);
        self.positions.len() - 1
    }

    /// One fixed simulation step: the systems in a fixed order.
    pub fn update(&mut self, dt: f64) {
        movement(&mut self.positions, &self.velocities, dt);
        bounce(
            &mut self.positions,
            &mut self.velocities,
            &mut self.bounces,
            self.arena,
        );
    }
}

fn movement(positions: &mut [Vec2], velocities: &[Vec2], dt: f64) {
    for (p, v) in positions.iter_mut().zip(velocities) {
        p.x += v.x * dt;
        p.y += v.y * dt;
    }
}

fn bounce(positions: &mut [Vec2], velocities: &mut [Vec2], bounces: &mut [u32], arena: Vec2) {
    for ((p, v), n) in positions.iter_mut().zip(velocities).zip(bounces) {
        for (pos, vel, max) in [(&mut p.x, &mut v.x, arena.x), (&mut p.y, &mut v.y, arena.y)] {
            if *pos < 0.0 || *pos > max {
                *pos = pos.clamp(0.0, max);
                *vel = -*vel;
                *n += 1;
            }
        }
    }
}
// ANCHOR_END: world

/// Runs the game loop over a sequence of measured frame times and returns the world.
#[must_use]
pub fn simulate(mut world: World, step: Duration, frames: &[Duration]) -> World {
    let mut clock = FixedStep::new(step, 8);
    for &frame in frames {
        for _ in 0..clock.advance(frame) {
            world.update(step.as_secs_f64());
        }
        // render(&world, clock.alpha()) would go here
    }
    world
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> World {
        let mut w = World {
            arena: Vec2 { x: 100.0, y: 50.0 },
            ..World::default()
        };
        w.spawn(Vec2 { x: 10.0, y: 10.0 }, Vec2 { x: 37.0, y: -23.0 });
        w.spawn(Vec2 { x: 90.0, y: 40.0 }, Vec2 { x: -51.0, y: 17.0 });
        w
    }

    #[test]
    fn simulation_is_identical_at_any_frame_rate() {
        let step = Duration::from_micros(16_000); // Duration arithmetic is exact (integer nanoseconds)
        // 10 s of game time as 62.5 fps, 250 fps and irregular frames: 625 steps each.
        let fps60 = vec![Duration::from_micros(16_000); 625];
        let fast = vec![Duration::from_micros(4_000); 2500];
        let irregular: Vec<Duration> = (0..1000)
            .map(|i| Duration::from_micros([3_000, 17_000, 7_000, 13_000][i % 4]))
            .collect();
        let a = simulate(world(), step, &fps60);
        let b = simulate(world(), step, &fast);
        let c = simulate(world(), step, &irregular);
        assert_eq!(a, b, "same number of identical steps → bit-identical state");
        assert_eq!(a, c);
        assert!(
            a.bounces.iter().all(|&n| n > 0),
            "the entities actually hit walls"
        );
        assert!(
            a.positions
                .iter()
                .all(|p| (0.0..=100.0).contains(&p.x) && (0.0..=50.0).contains(&p.y))
        );
    }

    #[test]
    fn accumulator_alpha_and_spiral_of_death_cap() {
        let mut c = FixedStep::new(Duration::from_millis(10), 4);
        assert_eq!(c.advance(Duration::from_millis(25)), 2);
        assert!((c.alpha() - 0.5).abs() < 1e-9, "5 ms of 10 ms left over");
        assert_eq!(c.advance(Duration::from_secs(10)), 4, "capped");
        assert_eq!(c.alpha(), 0.0, "backlog dropped");
    }
}
