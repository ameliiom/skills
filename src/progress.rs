//! A player's progress: the only stored state. Levels, points and perks derive from it.
use crate::tree::{Curve, Tree};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// One tree's progress.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// Every bit of experience earned on the tree, ever.
    pub xp: f64,
    pub unlocked: BTreeSet<String>,
    /// Bought nodes the player switched off: still bought (their points spent, the nodes after
    /// them open), but their perks are not given until switched on again.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub off: BTreeSet<String>,
    /// For nodes with a deed: how far the player is (their statistic, kept at most the count).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deeds: BTreeMap<String, u32>,
}

impl Track {
    /// Whether `node` is bought and switched on: its perks are given.
    pub fn active(&self, node: &str) -> bool {
        self.unlocked.contains(node) && !self.off.contains(node)
    }
}

/// A player's progress on every tree, by tree id. Trees no pack defines any more stay here
/// untouched, so removing a pack and adding it back loses nothing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub trees: BTreeMap<String, Track>,
}

/// Where experience stands inside a level, for the bar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    pub level: u32,
    /// Experience into this level, and what the next one needs (0 at the top).
    pub into: f64,
    pub next: f64,
}

impl Curve {
    /// The experience level `n + 1` needs on top of level `n`.
    pub fn need(&self, n: u32) -> f64 {
        (self.base + self.step * f64::from(n)).max(1.0)
    }

    /// The level `xp` reaches, capped at `top`.
    pub fn level(&self, xp: f64, top: u32) -> Level {
        let mut left = xp.max(0.0);
        let mut level = 0;
        while level < top {
            let need = self.need(level);
            if left < need {
                return Level { level, into: left, next: need };
            }
            left -= need;
            level += 1;
        }
        Level { level, into: 0.0, next: 0.0 }
    }
}

/// Why a node can't be unlocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NoSuchNode,
    Unlocked,
    Needs,
    /// Its deed isn't done yet.
    Deed,
    Points,
}

/// How a node shows on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeState {
    Unlocked,
    /// Bought, and switched off by the player: one click switches it on.
    Off,
    /// Its needs are met and there are points enough: one click unlocks it.
    Open,
    /// Its needs are met, the points aren't yet.
    Affordable,
    Locked,
}

/// One tree seen through one player's progress.
pub struct View<'a> {
    pub tree: &'a Tree,
    pub track: Option<&'a Track>,
}

impl<'a> View<'a> {
    pub fn new(tree: &'a Tree, progress: &'a Progress) -> Self {
        Self { tree, track: progress.trees.get(&tree.id) }
    }

    fn unlocked(&self, id: &str) -> bool {
        self.track.is_some_and(|t| t.unlocked.contains(id))
    }

    pub fn level(&self) -> Level {
        let xp = self.track.map_or(0.0, |t| t.xp);
        self.tree.curve.level(xp, self.tree.total_cost())
    }

    /// Points spent on nodes this tree still has.
    pub fn spent(&self) -> u32 {
        self.tree.nodes.iter().filter(|n| self.unlocked(&n.id)).map(|n| n.cost).sum()
    }

    /// One point per level, minus what is spent.
    pub fn points(&self) -> u32 {
        self.level().level.saturating_sub(self.spent())
    }

    pub fn check(&self, node: &str) -> Result<(), Refusal> {
        let n = self.tree.node(node).ok_or(Refusal::NoSuchNode)?;
        if self.unlocked(node) {
            return Err(Refusal::Unlocked);
        }
        if !n.needs.iter().all(|d| self.unlocked(d)) {
            return Err(Refusal::Needs);
        }
        if self.deed(node).is_some_and(|(done, of)| done < of) {
            return Err(Refusal::Deed);
        }
        if self.points() < n.cost {
            return Err(Refusal::Points);
        }
        Ok(())
    }

    /// A feat node's progress: (done, count), None for a node without a deed.
    pub fn deed(&self, node: &str) -> Option<(u32, u32)> {
        let deed = self.tree.node(node)?.deed.as_ref()?;
        let done = self.track.and_then(|t| t.deeds.get(node)).copied().unwrap_or(0);
        Some((done.min(deed.count), deed.count))
    }

    pub fn state(&self, node: &str) -> NodeState {
        match self.check(node) {
            Ok(()) => NodeState::Open,
            Err(Refusal::Unlocked) if self.track.is_some_and(|t| t.off.contains(node)) => NodeState::Off,
            Err(Refusal::Unlocked) => NodeState::Unlocked,
            Err(Refusal::Points) => NodeState::Affordable,
            Err(_) => NodeState::Locked,
        }
    }
}

impl Progress {
    /// The player's statistic for a feat node is now `value`: kept (at most the count). True when
    /// it changed.
    pub fn deed(&mut self, tree: &Tree, node: &str, value: u32) -> bool {
        let Some(deed) = tree.node(node).and_then(|n| n.deed.as_ref()) else { return false };
        let track = self.trees.entry(tree.id.clone()).or_default();
        let value = value.min(deed.count);
        track.deeds.insert(node.to_owned(), value) != Some(value)
    }

    /// Unlocks `node` on `tree` when [`View::check`] allows it.
    pub fn unlock(&mut self, tree: &Tree, node: &str) -> Result<(), Refusal> {
        View::new(tree, self).check(node)?;
        self.trees.entry(tree.id.clone()).or_default().unlocked.insert(node.into());
        Ok(())
    }

    /// Switches a bought `node` off, or back on. Refused for a node not bought.
    pub fn toggle(&mut self, tree: &Tree, node: &str) -> Result<bool, Refusal> {
        let track = self.trees.get_mut(&tree.id).filter(|t| t.unlocked.contains(node)).ok_or(Refusal::NoSuchNode)?;
        if track.off.remove(node) {
            Ok(true)
        } else {
            track.off.insert(node.to_owned());
            Ok(false)
        }
    }

    /// Adds experience to `tree`; returns the levels gained (for the toast).
    pub fn earn(&mut self, tree: &Tree, xp: f64) -> u32 {
        if !(xp.is_finite() && xp > 0.0) {
            return 0;
        }
        let before = View::new(tree, self).level().level;
        self.trees.entry(tree.id.clone()).or_default().xp += xp;
        View::new(tree, self).level().level - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Node;

    fn tree() -> Tree {
        let node = |id: &str, cost, needs: &[&str]| Node {
            id: id.into(),
            title: None,
            icon: "minecraft:stone".into(),
            at: [0, 0],
            cost,
            needs: needs.iter().map(|s| s.to_string()).collect(),
            perks: vec![],
            deed: None,
        };
        Tree {
            id: "skills:mining".into(),
            title: String::new(),
            icon: String::new(),
            background: String::new(),
            order: 0,
            curve: Curve { base: 10.0, step: 5.0 },
            sources: vec![],
            nodes: vec![node("a", 1, &[]), node("b", 2, &["a"])],
        }
    }

    #[test]
    fn levels_follow_the_curve_and_stop_at_the_total_cost() {
        let c = Curve { base: 10.0, step: 5.0 };
        assert_eq!(c.level(0.0, 3), Level { level: 0, into: 0.0, next: 10.0 });
        assert_eq!(c.level(24.0, 3), Level { level: 1, into: 14.0, next: 15.0 });
        assert_eq!(c.level(1e9, 3).level, 3);
    }

    #[test]
    fn unlocking_spends_points_and_respects_needs() {
        let t = tree();
        let mut p = Progress::default();
        assert_eq!(p.unlock(&t, "a"), Err(Refusal::Points));
        assert_eq!(p.earn(&t, 10.0), 1);
        assert_eq!(View::new(&t, &p).state("b"), NodeState::Locked);
        assert_eq!(p.unlock(&t, "b"), Err(Refusal::Needs));
        assert_eq!(p.unlock(&t, "a"), Ok(()));
        assert_eq!(p.unlock(&t, "a"), Err(Refusal::Unlocked));
        assert_eq!(View::new(&t, &p).state("b"), NodeState::Affordable);
        p.earn(&t, 1e6);
        assert_eq!(View::new(&t, &p).points(), 2);
        assert_eq!(p.unlock(&t, "b"), Ok(()));
        assert_eq!(View::new(&t, &p).points(), 0);
    }

    #[test]
    fn bad_experience_is_ignored() {
        let t = tree();
        let mut p = Progress::default();
        for xp in [f64::NAN, -5.0, 0.0, f64::INFINITY] {
            assert_eq!(p.earn(&t, xp), 0);
        }
        assert!(p.trees.is_empty());
    }

    /// Law: whatever is earned and clicked, points never go negative and spent never exceeds levels.
    #[test]
    fn points_never_overspend() {
        let t = tree();
        let mut p = Progress::default();
        for step in 0..200u32 {
            p.earn(&t, f64::from(step % 7));
            let _ = p.unlock(&t, if step % 2 == 0 { "a" } else { "b" });
            let v = View::new(&t, &p);
            assert!(v.spent() <= v.level().level);
        }
    }

    #[test]
    fn a_feat_node_waits_for_its_deed() {
        use crate::tree::Deed;
        let mut tree = tree();
        tree.curve = Curve { base: 1.0, step: 0.0 };
        tree.nodes = vec![];
        tree.nodes.push(Node {
            id: "deep".into(),
            title: None,
            icon: "minecraft:deepslate".into(),
            at: [0, 0],
            cost: 1,
            needs: vec![],
            perks: vec![],
            deed: Some(Deed { stat: "minecraft:mined".into(), of: "minecraft:deepslate".into(), count: 100 }),
        });
        let mut p = Progress::default();
        p.earn(&tree, 50.0);
        assert_eq!(View::new(&tree, &p).deed("deep"), Some((0, 100)));
        assert_eq!(p.unlock(&tree, "deep"), Err(Refusal::Deed));
        assert!(p.deed(&tree, "deep", 37));
        assert!(!p.deed(&tree, "deep", 37), "no change, nothing to send");
        assert_eq!(View::new(&tree, &p).deed("deep"), Some((37, 100)));
        assert!(p.deed(&tree, "deep", 250));
        assert_eq!(View::new(&tree, &p).deed("deep"), Some((100, 100)), "kept at the count");
        assert_eq!(p.unlock(&tree, "deep"), Ok(()));
    }
}
