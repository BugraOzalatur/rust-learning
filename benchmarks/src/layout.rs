//! Array of Structures (AoS) vs Structure of Arrays (SoA).

// ANCHOR: aos_soa
/// AoS: each particle's fields are adjacent in memory (40 bytes per particle).
#[derive(Debug, Clone, Copy, Default)]
pub struct Particle {
    /// Position.
    pub pos: [f64; 3],
    /// Mass.
    pub mass: f64,
    /// Identifier (cold data, rarely read).
    pub id: u64,
}

/// SoA: each field is its own contiguous array.
#[derive(Debug, Clone, Default)]
pub struct Particles {
    /// x, y, z positions.
    pub pos: Vec<[f64; 3]>,
    /// Masses.
    pub mass: Vec<f64>,
    /// Identifiers.
    pub id: Vec<u64>,
}

/// Total mass, AoS layout: reading 8 useful bytes out of every 40 loaded.
#[must_use]
pub fn total_mass_aos(ps: &[Particle]) -> f64 {
    ps.iter().map(|p| p.mass).sum()
}

/// Total mass, SoA layout: every byte loaded is used, and the loop is easy to vectorize.
#[must_use]
pub fn total_mass_soa(ps: &Particles) -> f64 {
    ps.mass.iter().sum()
}

/// Integer variant, AoS. Integer addition is associative, so LLVM may
/// reorder and vectorize the reduction. Whether it does depends on the layout.
#[must_use]
pub fn id_checksum_aos(ps: &[Particle]) -> u64 {
    ps.iter().map(|p| p.id).fold(0, u64::wrapping_add)
}

/// Integer variant, SoA.
#[must_use]
pub fn id_checksum_soa(ps: &Particles) -> u64 {
    ps.id.iter().copied().fold(0, u64::wrapping_add)
}
// ANCHOR_END: aos_soa

/// Deterministic test data in both layouts.
#[must_use]
pub fn make(n: usize) -> (Vec<Particle>, Particles) {
    let mut aos = Vec::with_capacity(n);
    let mut soa = Particles {
        pos: Vec::with_capacity(n),
        mass: Vec::with_capacity(n),
        id: Vec::with_capacity(n),
    };
    for i in 0..n {
        let f = i as f64; // exact for i < 2^53: fine for test data
        let p = Particle {
            pos: [f, f * 2.0, f * 3.0],
            mass: (i % 7) as f64 + 0.5,
            id: i as u64,
        };
        soa.pos.push(p.pos);
        soa.mass.push(p.mass);
        soa.id.push(p.id);
        aos.push(p);
    }
    (aos, soa)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_agree() {
        let (aos, soa) = make(10_000);
        assert!((total_mass_aos(&aos) - total_mass_soa(&soa)).abs() < 1e-6);
        assert_eq!(id_checksum_aos(&aos), id_checksum_soa(&soa));
        assert_eq!(std::mem::size_of::<Particle>(), 40); // repr(Rust), but no padding is possible here
    }
}
