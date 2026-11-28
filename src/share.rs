//! Experience for friends nearby: the earner keeps all of theirs, and every other player in the
//! same dimension within the radius earns the same on the same tree (the owner's rule: each player
//! earns alike, nothing is split or shared out).

/// A player as sharing sees them, by any id (their UUID on the server).
pub struct Near<'a, K> {
    pub id: K,
    pub dimension: &'a str,
    pub at: [f64; 3],
}

/// Who earns what from `earner` gaining `xp`: the earner first, then each friend within `radius`
/// blocks in the same dimension, every one of them `xp` (a radius of 0 keeps it to the earner).
pub fn split<K: Copy + PartialEq>(earner: &Near<'_, K>, xp: f64, others: &[Near<'_, K>], radius: f64) -> Vec<(K, f64)> {
    let mut out = vec![(earner.id, xp)];
    if xp <= 0.0 || radius <= 0.0 {
        return out;
    }
    for o in others {
        if o.id != earner.id && o.dimension == earner.dimension && crate::kit::near::within(o.at, earner.at, radius) {
            out.push((o.id, xp));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friends_in_range_and_dimension_earn_the_same() {
        let me = Near { id: "a", dimension: "minecraft:overworld", at: [0.0, 64.0, 0.0] };
        let others = [
            Near { id: "b", dimension: "minecraft:overworld", at: [20.0, 64.0, 20.0] },
            Near { id: "c", dimension: "minecraft:overworld", at: [40.0, 64.0, 0.0] },
            Near { id: "d", dimension: "minecraft:the_nether", at: [0.0, 64.0, 0.0] },
            Near { id: "a", dimension: "minecraft:overworld", at: [0.0, 64.0, 0.0] },
        ];
        assert_eq!(split(&me, 10.0, &others, 32.0), [("a", 10.0), ("b", 10.0)]);
        assert_eq!(split(&me, 10.0, &others, 0.0), [("a", 10.0)]);
    }
}
