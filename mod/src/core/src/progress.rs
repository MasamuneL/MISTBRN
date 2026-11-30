//! Progression (P5): practice experience, skill nodes and research, with the catalog as data.
//!
//! The catalog ([`CATALOG`]) names every node, research and practice category by a stable
//! code that is never reused: saves store codes, so a code's meaning is part of the format.
//! What a player owns lives in [`Progress`] inside the save; every change goes through
//! `persistence` (`observe`, `prepare_purchase`, `prepare_conclude`, `prepare_hint`), which
//! validates the whole save before replacing it.
//!
//! Points are never stored as a balance: a pool's earned points follow from its experience
//! (pair) or concluded research (knowledge), and its spent points from the ranks owned.
use crate::physics::ForceRules;
use crate::{Pair, PlayerState, ReserveRules};
use std::collections::BTreeMap;

/// Practice categories saved per player (one window each): 0–2 since schema 2, 3–10 since
/// schema 4 (P8), reserved for the pairs whose powers arrive in P8.
pub const PRACTICE_CATEGORIES: usize = 11;
/// The practice windows schema 2 and 3 store; schema 4 stores the rest after them.
pub const LEGACY_WINDOWS: usize = 3;
/// The largest code a node may use: a purchase carries `(code mod 64) << 2 | rank` in a byte,
/// under op 6 (codes 0–63) or op 9 (64–127).
pub const MAX_CODE: u16 = 127;
/// The largest research code: a hint request carries `code << 2 | index` in a byte.
pub const MAX_RESEARCH_CODE: u16 = 63;
/// The flare multiplier, in thousandths, before `NodeEffect::FlareCostMilli` (×3).
pub const BASE_FLARE_MILLI: u64 = 3_000;

/// Where a node's cost is paid from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pool {
    /// Experience points of one pair; never transferred to another.
    Pair(Pair),
    /// General knowledge, granted only by concluded research.
    Knowledge,
    /// A bridge between two neighbouring sectors of the map (P8): its cost is paid in full from
    /// each of the two pairs.
    Bridge(Pair, Pair),
}

impl Pool {
    /// Whether this pool takes points from `pair`.
    pub fn charges(self, pair: Pair) -> bool {
        match self {
            Pool::Pair(p) => p == pair,
            Pool::Bridge(a, b) => a == pair || b == pair,
            Pool::Knowledge => false,
        }
    }
}

/// Two pairs whose sectors touch on the map: the allomantic table's neighbours (not the
/// diagonal ones, iron/steel–copper/bronze and tin/pewter–zinc/brass).
pub fn neighbours(a: Pair, b: Pair) -> bool {
    let (x, y) = (pair_index(a), pair_index(b));
    x != y && x + y != 3
}

/// What a node's current rank does. `Rank::value` is absolute for that rank, not a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeEffect {
    /// Extra range of iron and steel, in blocks.
    ReachBlocks,
    /// Extra acceleration of iron and steel, in percent.
    AccelPercent,
    /// Extra acceleration when pushing an anchor below the feet, in percent.
    PushBelowPercent,
    /// `ReserveRules::reduction_milli`.
    ReductionMilli,
    /// `ReserveRules::capacity_bonus_milli`.
    CapacityBonusMilli,
    /// Thousandths taken off the flare multiplier (×3 = 3000; P8). Derived when used, not saved.
    FlareCostMilli,
    /// Extra share of each vial's credit, in thousandths, up to the capacity (P8).
    DosingMilli,
    /// Metals lit at once beyond `BASE_BURN_LIMIT` (P8).
    ExtraBurning,
    /// Thousandths taken off the end-of-flare penalties: pewter's drag, tin's stun (P8).
    TransitionMilli,
    /// A technique that is there or not (value 1); its sub-nodes tune it (P8).
    Technique,
    /// Tin: farther fog, in percent.
    TinRangePercent,
    /// Tin: thousandths taken off darkness and blindness.
    ClarityMilli,
    /// Tin's hearing: extra range in blocks, extra memory in ticks.
    HearingRangeBlocks,
    HearingMemoryTicks,
    /// Pewter: extra attack damage, extra damage taken off, in percent.
    PewterStrengthPercent,
    PewterEndurancePercent,
    /// Pewter's jump: extra jump power, extra fall damage taken off, in percent.
    JumpPercent,
    CushionPercent,
    /// Steel's push off an anchor below the feet with pewter lit, in percent (bridge).
    SteelBodyPercent,
    /// Zinc and brass: extra range in blocks, extra ticks the effect lasts after the metal.
    ZincRangeBlocks,
    ZincAfterTicks,
    BrassRangeBlocks,
    BrassAfterTicks,
    /// Courage: extra effect level, extra ticks.
    CourageLevel,
    CourageTicks,
    /// Retreat: extra distance in blocks, extra speed in percent.
    RetreatBlocks,
    RetreatPercent,
    /// Persuasion: the discount, in percent (its nodes add up), and extra ticks it lasts.
    PersuasionPercent,
    PersuasionTicks,
    /// Extra range of the four external metals (iron, steel, zinc, brass), in blocks (bridge).
    OuterReachBlocks,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requirement {
    /// Another node at this rank or above.
    Node { code: u16, rank: u8 },
    /// A concluded research.
    Discovery { code: u16 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rank {
    pub cost: u16,
    pub value: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NodeDef {
    pub code: u16,
    /// Stable name for logs and translation keys (`node.mistbrn.<key>`).
    pub key: &'static str,
    pub pool: Pool,
    pub effect: NodeEffect,
    pub ranks: &'static [Rank],
    pub requires: &'static [Requirement],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResearchDef {
    pub code: u16,
    pub key: &'static str,
    /// The pair whose experience the conclusion grants (and that must be unlocked).
    pub pair: Pair,
    /// Bits of the evidence that counts; any `needed` of them make it ready.
    pub evidence: u8,
    pub needed: u8,
    /// Voluntary hints, revealed one by one.
    pub hints: u8,
    pub pair_xp: u32,
    pub knowledge: u16,
}

/// A milestone (P6): claimed once per player, by the server, when it sees the deed done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MilestoneDef {
    /// The milestone's bit in the saved mask: stable, never reused.
    pub bit: u8,
    /// Stable name for logs and translation keys (`milestone.mistbrn.<key>`).
    pub key: &'static str,
    /// The pair the claim unlocks (not selected), if any.
    pub unlocks: Option<Pair>,
    /// General knowledge points the claim grants.
    pub knowledge: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PracticeDef {
    pub category: u8,
    pub key: &'static str,
    pub pair: Pair,
    pub xp: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub nodes: &'static [NodeDef],
    pub research: &'static [ResearchDef],
    pub milestones: &'static [MilestoneDef],
    pub practice: &'static [PracticeDef],
    /// Length of a practice window, in game-time ticks.
    pub window_ticks: u64,
    /// Share of a category's experience for the 1st, 2nd, ... action in one window; 0 after.
    pub falloff_percent: &'static [u8],
    /// Cumulative pair experience that earns each point, then one more every `point_step`.
    pub point_thresholds: &'static [u32],
    pub point_step: u32,
    /// Pairs whose first vial unlocks them (the tutorial).
    pub tutorial_pairs: &'static [Pair],
}

pub const NODE_REACH: u16 = 1;
pub const NODE_ACCEL: u16 = 2;
pub const NODE_COIN_JUMP: u16 = 3;
pub const NODE_ECONOMY: u16 = 16;
pub const NODE_CAPACITY: u16 = 17;
pub const NODE_FLARE_COST: u16 = 18;
pub const NODE_DOSING: u16 = 20;
pub const NODE_SIMULTANEOUS: u16 = 19;
pub const NODE_TRANSITION: u16 = 21;
pub const NODE_STEEL_BODY: u16 = 24;
pub const NODE_TIN_RANGE: u16 = 40;
pub const NODE_TIN_CLARITY: u16 = 41;
pub const NODE_HEARING: u16 = 42;
pub const NODE_HEARING_RANGE: u16 = 43;
pub const NODE_HEARING_MEMORY: u16 = 44;
pub const NODE_PEWTER_STRENGTH: u16 = 48;
pub const NODE_PEWTER_ENDURANCE: u16 = 49;
pub const NODE_PEWTER_JUMP: u16 = 50;
pub const NODE_JUMP_HEIGHT: u16 = 51;
pub const NODE_JUMP_CUSHION: u16 = 52;
pub const NODE_REFLEXES: u16 = 56;
pub const NODE_OUTER_REACH: u16 = 27;
pub const NODE_ZINC_RANGE: u16 = 64;
pub const NODE_ZINC_DURATION: u16 = 65;
pub const NODE_COURAGE: u16 = 66;
pub const NODE_COURAGE_LEVEL: u16 = 67;
pub const NODE_COURAGE_DURATION: u16 = 68;
pub const NODE_BRASS_RANGE: u16 = 72;
pub const NODE_BRASS_DURATION: u16 = 73;
pub const NODE_RETREAT: u16 = 74;
pub const NODE_RETREAT_DISTANCE: u16 = 75;
pub const NODE_RETREAT_SPEED: u16 = 76;
pub const NODE_PERSUASION: u16 = 77;
pub const NODE_PERSUASION_POWER: u16 = 78;
pub const NODE_PERSUASION_DURATION: u16 = 79;
pub const NODE_SELECTIVE: u16 = 80;
pub const RESEARCH_ANCHOR: u16 = 1;
/// Tin and pewter's research (P8): opens Reflexes.
pub const RESEARCH_THRESHOLD: u16 = 2;
/// A creature heard (a sound within reach) without a line of sight, tin lit.
pub const EVIDENCE_HEARD_UNSEEN: u8 = 1;
/// A fall of 12 blocks or more survived with pewter lit.
pub const EVIDENCE_PEWTER_FALL: u8 = 2;
/// Tin lit with darkness or blindness on.
pub const EVIDENCE_TIN_DARK: u8 = 4;
/// Zinc and brass's research (P8): opens Selective influence.
pub const RESEARCH_EMOTION: u16 = 3;
/// A neutral creature provoked.
pub const EVIDENCE_PROVOKED_NEUTRAL: u8 = 1;
/// A hostile creature that was chasing the player soothed.
pub const EVIDENCE_SOOTHED_CHASER: u8 = 2;
/// One creature provoked and soothed within `powers::EMOTION_PAIR_TICKS`.
pub const EVIDENCE_BOTH: u8 = 4;
/// Evidence of the anchor principle: a loose metal item pulled into the hand.
pub const EVIDENCE_ITEM_PULLED: u8 = 1;
/// A pull towards a block anchor that moved the player.
pub const EVIDENCE_SELF_PULL: u8 = 2;
/// A push off an anchor below the feet that lifted the player.
pub const EVIDENCE_PUSH_LIFT: u8 = 4;
/// Entering a bastion remnant: unlocks tin and pewter.
pub const MILESTONE_BASTION: u8 = 1;
/// Killing an elder guardian: unlocks zinc and brass.
pub const MILESTONE_ELDER_GUARDIAN: u8 = 2;
/// Opening an unopened ancient city chest: unlocks copper and bronze.
pub const MILESTONE_ANCIENT_CITY: u8 = 4;
/// Killing the ender dragon: general knowledge (the final mastery).
pub const MILESTONE_DRAGON: u8 = 8;
pub const PRACTICE_ANCHOR_MOVE: u8 = 0;
pub const PRACTICE_COIN_JUMP: u8 = 1;
pub const PRACTICE_COIN_HIT: u8 = 2;
/// A hit on a creature Hearing marked while it was out of sight (P8).
pub const PRACTICE_HEARD_HIT: u8 = 3;
/// A fall of 8 blocks or more survived with pewter lit.
pub const PRACTICE_PEWTER_FALL: u8 = 4;
/// A hostile creature killed with pewter lit.
pub const PRACTICE_PEWTER_FIGHT: u8 = 5;
/// A provoked creature came within 3 blocks of the player.
pub const PRACTICE_PROVOKE: u8 = 6;
/// A hostile creature that had the player as target stayed soothed 100 ticks.
pub const PRACTICE_SOOTHE: u8 = 7;
/// An ally with courage hit a creature.
pub const PRACTICE_ALLY: u8 = 8;

const fn rank(cost: u16, value: u16) -> Rank {
    Rank { cost, value }
}

/// The first vertical slice (P5); trial values, not balance.
pub const CATALOG: Catalog = Catalog {
    nodes: &[
        NodeDef {
            code: NODE_REACH,
            key: "reach",
            pool: Pool::Pair(Pair::IronSteel),
            effect: NodeEffect::ReachBlocks,
            ranks: &[rank(1, 2), rank(2, 4), rank(3, 6)],
            requires: &[],
        },
        NodeDef {
            code: NODE_ACCEL,
            key: "accel",
            pool: Pool::Pair(Pair::IronSteel),
            effect: NodeEffect::AccelPercent,
            ranks: &[rank(1, 10), rank(2, 20), rank(3, 30)],
            requires: &[Requirement::Node {
                code: NODE_REACH,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_COIN_JUMP,
            key: "coin_jump",
            pool: Pool::Pair(Pair::IronSteel),
            effect: NodeEffect::PushBelowPercent,
            ranks: &[rank(2, 25)],
            requires: &[Requirement::Discovery {
                code: RESEARCH_ANCHOR,
            }],
        },
        NodeDef {
            code: NODE_ECONOMY,
            key: "economy",
            pool: Pool::Knowledge,
            effect: NodeEffect::ReductionMilli,
            ranks: &[rank(1, 50), rank(2, 100)],
            requires: &[],
        },
        NodeDef {
            code: NODE_CAPACITY,
            key: "capacity",
            pool: Pool::Knowledge,
            effect: NodeEffect::CapacityBonusMilli,
            ranks: &[rank(1, 100), rank(2, 250)],
            requires: &[],
        },
        // P8: ×3 → ×2.7 → ×2.4.
        NodeDef {
            code: NODE_FLARE_COST,
            key: "flare_cost",
            pool: Pool::Knowledge,
            effect: NodeEffect::FlareCostMilli,
            ranks: &[rank(1, 300), rank(2, 600)],
            requires: &[Requirement::Node {
                code: NODE_ECONOMY,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_DOSING,
            key: "dosing",
            pool: Pool::Knowledge,
            effect: NodeEffect::DosingMilli,
            ranks: &[rank(1, 100), rank(2, 200)],
            requires: &[Requirement::Node {
                code: NODE_CAPACITY,
                rank: 1,
            }],
        },
        // P8, tin and pewter (trial values).
        NodeDef {
            code: NODE_SIMULTANEOUS,
            key: "simultaneous",
            pool: Pool::Knowledge,
            effect: NodeEffect::ExtraBurning,
            ranks: &[rank(2, 1), rank(4, 2)],
            requires: &[Requirement::Node {
                code: NODE_CAPACITY,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_TRANSITION,
            key: "transition",
            pool: Pool::Knowledge,
            effect: NodeEffect::TransitionMilli,
            ranks: &[rank(2, 250), rank(4, 500)],
            requires: &[Requirement::Node {
                code: NODE_FLARE_COST,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_TIN_RANGE,
            key: "tin_range",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::TinRangePercent,
            ranks: &[rank(1, 25), rank(2, 50), rank(3, 75)],
            requires: &[],
        },
        NodeDef {
            code: NODE_TIN_CLARITY,
            key: "tin_clarity",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::ClarityMilli,
            ranks: &[rank(1, 333), rank(2, 666), rank(3, 1000)],
            requires: &[],
        },
        NodeDef {
            code: NODE_HEARING,
            key: "hearing",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::Technique,
            ranks: &[rank(2, 1)],
            requires: &[Requirement::Node {
                code: NODE_TIN_RANGE,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_HEARING_RANGE,
            key: "hearing_range",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::HearingRangeBlocks,
            ranks: &[rank(1, 4), rank(2, 8)],
            requires: &[Requirement::Node {
                code: NODE_HEARING,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_HEARING_MEMORY,
            key: "hearing_memory",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::HearingMemoryTicks,
            ranks: &[rank(1, 20), rank(2, 40)],
            requires: &[Requirement::Node {
                code: NODE_HEARING,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_PEWTER_STRENGTH,
            key: "pewter_strength",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::PewterStrengthPercent,
            ranks: &[rank(1, 10), rank(2, 20), rank(3, 30)],
            requires: &[],
        },
        NodeDef {
            code: NODE_PEWTER_ENDURANCE,
            key: "pewter_endurance",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::PewterEndurancePercent,
            ranks: &[rank(1, 5), rank(2, 10), rank(3, 15)],
            requires: &[],
        },
        NodeDef {
            code: NODE_PEWTER_JUMP,
            key: "pewter_jump",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::Technique,
            ranks: &[rank(2, 1)],
            requires: &[Requirement::Node {
                code: NODE_PEWTER_STRENGTH,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_JUMP_HEIGHT,
            key: "jump_height",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::JumpPercent,
            ranks: &[rank(1, 10), rank(2, 20)],
            requires: &[Requirement::Node {
                code: NODE_PEWTER_JUMP,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_JUMP_CUSHION,
            key: "jump_cushion",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::CushionPercent,
            ranks: &[rank(1, 10), rank(2, 20)],
            requires: &[Requirement::Node {
                code: NODE_PEWTER_JUMP,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_REFLEXES,
            key: "reflexes",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::Technique,
            ranks: &[rank(4, 1)],
            requires: &[
                Requirement::Node {
                    code: NODE_HEARING,
                    rank: 1,
                },
                Requirement::Node {
                    code: NODE_PEWTER_JUMP,
                    rank: 1,
                },
                Requirement::Discovery {
                    code: RESEARCH_THRESHOLD,
                },
            ],
        },
        // The bridge between iron/steel and tin/pewter: the two second techniques facing it.
        NodeDef {
            code: NODE_STEEL_BODY,
            key: "steel_body",
            pool: Pool::Bridge(Pair::IronSteel, Pair::TinPewter),
            effect: NodeEffect::SteelBodyPercent,
            ranks: &[rank(2, 15)],
            requires: &[
                Requirement::Node {
                    code: NODE_COIN_JUMP,
                    rank: 1,
                },
                Requirement::Node {
                    code: NODE_HEARING,
                    rank: 1,
                },
            ],
        },
        NodeDef {
            code: NODE_ZINC_RANGE,
            key: "zinc_range",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::ZincRangeBlocks,
            ranks: &[rank(1, 4), rank(2, 8)],
            requires: &[],
        },
        NodeDef {
            code: NODE_ZINC_DURATION,
            key: "zinc_duration",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::ZincAfterTicks,
            ranks: &[rank(1, 60), rank(2, 120)],
            requires: &[],
        },
        NodeDef {
            code: NODE_COURAGE,
            key: "courage",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::Technique,
            ranks: &[rank(2, 1)],
            requires: &[Requirement::Node {
                code: NODE_ZINC_RANGE,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_COURAGE_LEVEL,
            key: "courage_level",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::CourageLevel,
            ranks: &[rank(2, 1)],
            requires: &[Requirement::Node {
                code: NODE_COURAGE,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_COURAGE_DURATION,
            key: "courage_duration",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::CourageTicks,
            ranks: &[rank(1, 100), rank(2, 200)],
            requires: &[Requirement::Node {
                code: NODE_COURAGE,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_BRASS_RANGE,
            key: "brass_range",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::BrassRangeBlocks,
            ranks: &[rank(1, 4), rank(2, 8)],
            requires: &[],
        },
        NodeDef {
            code: NODE_BRASS_DURATION,
            key: "brass_duration",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::BrassAfterTicks,
            ranks: &[rank(1, 60), rank(2, 120)],
            requires: &[],
        },
        NodeDef {
            code: NODE_RETREAT,
            key: "retreat",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::Technique,
            ranks: &[rank(2, 1)],
            requires: &[Requirement::Node {
                code: NODE_BRASS_RANGE,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_RETREAT_DISTANCE,
            key: "retreat_distance",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::RetreatBlocks,
            ranks: &[rank(1, 4), rank(2, 8)],
            requires: &[Requirement::Node {
                code: NODE_RETREAT,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_RETREAT_SPEED,
            key: "retreat_speed",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::RetreatPercent,
            ranks: &[rank(1, 20), rank(2, 40)],
            requires: &[Requirement::Node {
                code: NODE_RETREAT,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_PERSUASION,
            key: "persuasion",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::PersuasionPercent,
            ranks: &[rank(3, 30)],
            requires: &[Requirement::Node {
                code: NODE_RETREAT,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_PERSUASION_POWER,
            key: "persuasion_power",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::PersuasionPercent,
            ranks: &[rank(1, 20), rank(2, 40)],
            requires: &[Requirement::Node {
                code: NODE_PERSUASION,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_PERSUASION_DURATION,
            key: "persuasion_duration",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::PersuasionTicks,
            ranks: &[rank(1, 60), rank(2, 120)],
            requires: &[Requirement::Node {
                code: NODE_PERSUASION,
                rank: 1,
            }],
        },
        NodeDef {
            code: NODE_SELECTIVE,
            key: "selective_influence",
            pool: Pool::Pair(Pair::ZincBrass),
            effect: NodeEffect::Technique,
            ranks: &[rank(4, 1)],
            requires: &[
                Requirement::Node {
                    code: NODE_COURAGE,
                    rank: 1,
                },
                Requirement::Node {
                    code: NODE_RETREAT,
                    rank: 1,
                },
                Requirement::Discovery {
                    code: RESEARCH_EMOTION,
                },
            ],
        },
        // The general bridge between iron/steel and zinc/brass: a sub-node of the branches
        // facing it (iron's reach, brass's range).
        NodeDef {
            code: NODE_OUTER_REACH,
            key: "outer_reach",
            pool: Pool::Knowledge,
            effect: NodeEffect::OuterReachBlocks,
            ranks: &[rank(2, 2)],
            requires: &[
                Requirement::Node {
                    code: NODE_REACH,
                    rank: 1,
                },
                Requirement::Node {
                    code: NODE_BRASS_RANGE,
                    rank: 1,
                },
            ],
        },
    ],
    research: &[
        ResearchDef {
            code: RESEARCH_ANCHOR,
            key: "anchor_principle",
            pair: Pair::IronSteel,
            evidence: EVIDENCE_ITEM_PULLED | EVIDENCE_SELF_PULL | EVIDENCE_PUSH_LIFT,
            needed: 2,
            hints: 3,
            pair_xp: 200,
            knowledge: 3,
        },
        ResearchDef {
            code: RESEARCH_THRESHOLD,
            key: "threshold_principle",
            pair: Pair::TinPewter,
            evidence: EVIDENCE_HEARD_UNSEEN | EVIDENCE_PEWTER_FALL | EVIDENCE_TIN_DARK,
            needed: 2,
            hints: 3,
            pair_xp: 200,
            knowledge: 3,
        },
        ResearchDef {
            code: RESEARCH_EMOTION,
            key: "emotion_principle",
            pair: Pair::ZincBrass,
            evidence: EVIDENCE_PROVOKED_NEUTRAL | EVIDENCE_SOOTHED_CHASER | EVIDENCE_BOTH,
            needed: 2,
            hints: 3,
            pair_xp: 200,
            knowledge: 3,
        },
    ],
    milestones: &[
        MilestoneDef {
            bit: MILESTONE_BASTION,
            key: "bastion",
            unlocks: Some(Pair::TinPewter),
            knowledge: 0,
        },
        MilestoneDef {
            bit: MILESTONE_ELDER_GUARDIAN,
            key: "elder_guardian",
            unlocks: Some(Pair::ZincBrass),
            knowledge: 0,
        },
        MilestoneDef {
            bit: MILESTONE_ANCIENT_CITY,
            key: "ancient_city",
            unlocks: Some(Pair::CopperBronze),
            knowledge: 0,
        },
        MilestoneDef {
            bit: MILESTONE_DRAGON,
            key: "dragon",
            unlocks: None,
            knowledge: 3,
        },
    ],
    practice: &[
        PracticeDef {
            category: PRACTICE_ANCHOR_MOVE,
            key: "anchor_move",
            pair: Pair::IronSteel,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_COIN_JUMP,
            key: "coin_jump",
            pair: Pair::IronSteel,
            xp: 15,
        },
        PracticeDef {
            category: PRACTICE_COIN_HIT,
            key: "coin_hit",
            pair: Pair::IronSteel,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_HEARD_HIT,
            key: "heard_hit",
            pair: Pair::TinPewter,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_PEWTER_FALL,
            key: "pewter_fall",
            pair: Pair::TinPewter,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_PEWTER_FIGHT,
            key: "pewter_fight",
            pair: Pair::TinPewter,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_PROVOKE,
            key: "provoke",
            pair: Pair::ZincBrass,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_SOOTHE,
            key: "soothe",
            pair: Pair::ZincBrass,
            xp: 10,
        },
        PracticeDef {
            category: PRACTICE_ALLY,
            key: "ally",
            pair: Pair::ZincBrass,
            xp: 10,
        },
    ],
    window_ticks: 1200,
    falloff_percent: &[100, 50, 25],
    point_thresholds: &[100, 250, 450, 700, 1000],
    point_step: 400,
    tutorial_pairs: &[Pair::IronSteel],
};

/// Why the catalog is unusable (a programming error, caught by tests).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CatalogError {
    CodeOutOfRange(u16),
    DuplicateCode(u16),
    NoRanks(u16),
    TooManyRanks(u16),
    MissingRequirement(u16),
    RequirementRankOutOfRange(u16),
    Cycle(u16),
    EffectOutOfLimits(u16),
    BadResearch(u16),
    BadPractice(u8),
    BadMilestone(u8),
    BadThresholds,
    /// A bridge between pairs whose sectors do not touch (P8).
    BadBridge(u16),
}

/// One research's progress for a player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResearchState {
    pub evidence: u8,
    pub hints: u8,
    pub concluded: bool,
}

/// One practice category's window: when it opened (game time) and actions counted in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PracticeWindow {
    pub start: u64,
    pub count: u8,
}

/// Everything a player has learned. Kept on death and reconnect; changed only through the
/// functions of `persistence`, which validate it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub(crate) pair_xp: [u32; 4],
    pub(crate) nodes: BTreeMap<u16, u8>,
    pub(crate) research: BTreeMap<u16, ResearchState>,
    pub(crate) windows: [PracticeWindow; PRACTICE_CATEGORIES],
    /// Claimed milestones, one `MilestoneDef::bit` each (P6, schema 3).
    pub(crate) milestones: u8,
}

pub(crate) fn pair_index(pair: Pair) -> usize {
    match pair {
        Pair::IronSteel => 0,
        Pair::TinPewter => 1,
        Pair::ZincBrass => 2,
        Pair::CopperBronze => 3,
    }
}

impl Progress {
    /// A progress from its parts, for what the client is shown (never a save: saves come only
    /// from `decode_save`, which validates them). Zero ranks and default research are dropped.
    pub(crate) fn from_parts(
        pair_xp: [u32; 4],
        nodes: Vec<(u16, u8)>,
        research: Vec<(u16, ResearchState)>,
        milestones: u8,
    ) -> Self {
        Self {
            pair_xp,
            nodes: nodes.into_iter().filter(|(_, rank)| *rank > 0).collect(),
            research: research
                .into_iter()
                .filter(|(_, entry)| *entry != ResearchState::default())
                .collect(),
            windows: [PracticeWindow::default(); PRACTICE_CATEGORIES],
            milestones,
        }
    }
    pub fn pair_xp(&self, pair: Pair) -> u32 {
        self.pair_xp[pair_index(pair)]
    }
    /// Owned rank of a node (0: not owned).
    pub fn rank(&self, code: u16) -> u8 {
        self.nodes.get(&code).copied().unwrap_or(0)
    }
    pub fn nodes(&self) -> &BTreeMap<u16, u8> {
        &self.nodes
    }
    pub fn research(&self, code: u16) -> ResearchState {
        self.research.get(&code).copied().unwrap_or_default()
    }
    pub fn all_research(&self) -> &BTreeMap<u16, ResearchState> {
        &self.research
    }
    pub fn windows(&self) -> &[PracticeWindow; PRACTICE_CATEGORIES] {
        &self.windows
    }
    /// The claimed milestones' bits.
    pub fn milestones(&self) -> u8 {
        self.milestones
    }
    pub fn claimed(&self, bit: u8) -> bool {
        bit != 0 && self.milestones & bit == bit
    }
    pub fn discovered(&self, code: u16) -> bool {
        self.research(code).concluded
    }
    pub fn earned(&self, pool: Pool, catalog: &Catalog) -> u32 {
        match pool {
            Pool::Bridge(a, b) => self
                .earned(Pool::Pair(a), catalog)
                .min(self.earned(Pool::Pair(b), catalog)),
            Pool::Pair(pair) => points_for_xp(self.pair_xp(pair), catalog),
            Pool::Knowledge => {
                let research: u32 = catalog
                    .research
                    .iter()
                    .filter(|def| self.discovered(def.code))
                    .map(|def| u32::from(def.knowledge))
                    .sum();
                let milestones: u32 = catalog
                    .milestones
                    .iter()
                    .filter(|def| self.claimed(def.bit))
                    .map(|def| u32::from(def.knowledge))
                    .sum();
                research + milestones
            }
        }
    }
    /// Points spent from `pool`. A pair's include its share of every bridge it pays for; a
    /// bridge itself is not a pool of points (see `available`).
    pub fn spent(&self, pool: Pool, catalog: &Catalog) -> u32 {
        catalog
            .nodes
            .iter()
            .filter(|def| match pool {
                Pool::Pair(pair) => def.pool.charges(pair),
                _ => def.pool == pool,
            })
            .map(|def| {
                let owned = usize::from(self.rank(def.code)).min(def.ranks.len());
                def.ranks[..owned]
                    .iter()
                    .map(|r| u32::from(r.cost))
                    .sum::<u32>()
            })
            .sum()
    }
    /// Points that can still be spent from `pool` (never negative in a valid save). A bridge
    /// can spend what both of its pairs still have.
    pub fn available(&self, pool: Pool, catalog: &Catalog) -> u32 {
        if let Pool::Bridge(a, b) = pool {
            return self
                .available(Pool::Pair(a), catalog)
                .min(self.available(Pool::Pair(b), catalog));
        }
        self.earned(pool, catalog)
            .saturating_sub(self.spent(pool, catalog))
    }
    /// The flare multiplier in thousandths, with the nodes owned.
    pub fn flare_milli(&self, catalog: &Catalog) -> u64 {
        BASE_FLARE_MILLI - u64::from(self.effect(NodeEffect::FlareCostMilli, catalog))
    }
    /// How many metals may be lit at once, with the nodes owned (P8).
    pub fn burn_limit(&self, catalog: &Catalog) -> u8 {
        let extra = self.effect(NodeEffect::ExtraBurning, catalog).min(4) as u8;
        crate::BASE_BURN_LIMIT + extra
    }
    /// The current value of an effect (0 when no node with it is owned).
    pub fn effect(&self, effect: NodeEffect, catalog: &Catalog) -> u16 {
        catalog
            .nodes
            .iter()
            .filter(|def| def.effect == effect)
            .filter_map(|def| {
                let owned = usize::from(self.rank(def.code));
                (owned > 0).then(|| def.ranks.get(owned - 1).map_or(0, |r| r.value))
            })
            .sum()
    }
}

/// Points earned by a pool with `xp` experience.
pub fn points_for_xp(xp: u32, catalog: &Catalog) -> u32 {
    let reached = catalog
        .point_thresholds
        .iter()
        .take_while(|&&t| t <= xp)
        .count() as u32;
    match catalog.point_thresholds.last() {
        Some(&last) if xp > last && catalog.point_step > 0 => {
            reached + (xp - last) / catalog.point_step
        }
        _ => reached,
    }
}

/// Experience still needed for the next point of a pool with `xp`.
pub fn xp_to_next_point(xp: u32, catalog: &Catalog) -> u32 {
    if let Some(&next) = catalog.point_thresholds.iter().find(|&&t| t > xp) {
        return next - xp;
    }
    let last = catalog.point_thresholds.last().copied().unwrap_or(0);
    let step = catalog.point_step.max(1);
    step - (xp - last) % step
}

pub fn node_def(code: u16, catalog: &Catalog) -> Option<&'static NodeDef> {
    catalog.nodes.iter().find(|def| def.code == code)
}

pub fn research_def(code: u16, catalog: &Catalog) -> Option<&'static ResearchDef> {
    catalog.research.iter().find(|def| def.code == code)
}

pub fn milestone_def(bit: u8, catalog: &Catalog) -> Option<&'static MilestoneDef> {
    catalog.milestones.iter().find(|def| def.bit == bit)
}

/// Every bit the catalog's milestones use.
pub fn milestone_mask(catalog: &Catalog) -> u8 {
    catalog
        .milestones
        .iter()
        .fold(0, |mask, def| mask | def.bit)
}

pub fn practice_def(category: u8, catalog: &Catalog) -> Option<&'static PracticeDef> {
    catalog.practice.iter().find(|def| def.category == category)
}

fn requirement_met(progress: &Progress, requirement: &Requirement) -> bool {
    match *requirement {
        Requirement::Node { code, rank } => progress.rank(code) >= rank,
        Requirement::Discovery { code } => progress.discovered(code),
    }
}

/// Every requirement of `def` is met by `progress`.
pub fn requirements_met(progress: &Progress, def: &NodeDef) -> bool {
    def.requires.iter().all(|r| requirement_met(progress, r))
}

pub fn validate_catalog(catalog: &Catalog) -> Result<(), CatalogError> {
    let mut codes = Vec::new();
    for def in catalog.nodes {
        if def.code == 0 || def.code > MAX_CODE {
            return Err(CatalogError::CodeOutOfRange(def.code));
        }
        if codes.contains(&def.code) {
            return Err(CatalogError::DuplicateCode(def.code));
        }
        codes.push(def.code);
        if def.ranks.is_empty() {
            return Err(CatalogError::NoRanks(def.code));
        }
        // A request carries the rank in two bits.
        if def.ranks.len() > 3 {
            return Err(CatalogError::TooManyRanks(def.code));
        }
        let max = def.ranks.iter().map(|r| r.value).max().unwrap_or(0);
        let limit = match def.effect {
            NodeEffect::ReachBlocks => 16,
            NodeEffect::AccelPercent | NodeEffect::PushBelowPercent => 100,
            NodeEffect::ReductionMilli => 200,
            NodeEffect::CapacityBonusMilli => 500,
            NodeEffect::FlareCostMilli => 1_000,
            NodeEffect::DosingMilli => 500,
            NodeEffect::ExtraBurning => 2,
            NodeEffect::TransitionMilli => 500,
            NodeEffect::Technique => 1,
            NodeEffect::TinRangePercent => 100,
            NodeEffect::ClarityMilli => 1_000,
            NodeEffect::HearingRangeBlocks => 16,
            NodeEffect::HearingMemoryTicks => 100,
            NodeEffect::PewterStrengthPercent => 50,
            NodeEffect::PewterEndurancePercent => 25,
            NodeEffect::JumpPercent => 50,
            NodeEffect::CushionPercent => 30,
            NodeEffect::SteelBodyPercent => 50,
            NodeEffect::ZincRangeBlocks | NodeEffect::BrassRangeBlocks => 16,
            NodeEffect::ZincAfterTicks | NodeEffect::BrassAfterTicks => 400,
            NodeEffect::CourageLevel => 2,
            NodeEffect::CourageTicks => 400,
            NodeEffect::RetreatBlocks => 16,
            NodeEffect::RetreatPercent => 100,
            NodeEffect::PersuasionPercent => 40,
            NodeEffect::PersuasionTicks => 400,
            NodeEffect::OuterReachBlocks => 4,
        };
        // Flare steps of 100 keep consumption exact for any reduction step of 10.
        let coarse = def.effect == NodeEffect::FlareCostMilli
            && def.ranks.iter().any(|r| r.value % 100 != 0);
        if max > limit || coarse || def.ranks.windows(2).any(|w| w[1].value < w[0].value) {
            return Err(CatalogError::EffectOutOfLimits(def.code));
        }
        if let Pool::Bridge(a, b) = def.pool
            && !neighbours(a, b)
        {
            return Err(CatalogError::BadBridge(def.code));
        }
    }
    // Effects that land in ReserveRules add up across nodes: their sum keeps the reserve limits.
    for (effect, limit) in [
        (NodeEffect::ReductionMilli, 200u32),
        (NodeEffect::CapacityBonusMilli, 500),
        // The flare never costs less than burning: ×3 − 2 = ×1 at most.
        (NodeEffect::FlareCostMilli, 2_000),
        (NodeEffect::DosingMilli, 500),
        // Six metals lit at most; transition never removes more than the penalty.
        (NodeEffect::ExtraBurning, 4),
        (NodeEffect::TransitionMilli, 1_000),
        // Unflared; the flare adds 10 up to the 80 % cap.
        (NodeEffect::PersuasionPercent, 70),
    ] {
        let total: u32 = catalog
            .nodes
            .iter()
            .filter(|d| d.effect == effect)
            .map(|d| u32::from(d.ranks.last().map_or(0, |r| r.value)))
            .sum();
        if total > limit {
            return Err(CatalogError::EffectOutOfLimits(0));
        }
    }
    let mut research_codes = Vec::new();
    for def in catalog.research {
        let valid = def.code != 0
            && def.code <= MAX_RESEARCH_CODE
            && !research_codes.contains(&def.code)
            && def.evidence != 0
            && def.needed >= 1
            && u32::from(def.needed) <= def.evidence.count_ones()
            && def.hints <= 3;
        if !valid {
            return Err(CatalogError::BadResearch(def.code));
        }
        research_codes.push(def.code);
    }
    for def in catalog.nodes {
        for requirement in def.requires {
            match *requirement {
                Requirement::Node { code, rank } => {
                    let Some(other) = node_def(code, catalog) else {
                        return Err(CatalogError::MissingRequirement(def.code));
                    };
                    if rank == 0 || usize::from(rank) > other.ranks.len() {
                        return Err(CatalogError::RequirementRankOutOfRange(def.code));
                    }
                }
                Requirement::Discovery { code } => {
                    if research_def(code, catalog).is_none() {
                        return Err(CatalogError::MissingRequirement(def.code));
                    }
                }
            }
        }
        // Walk node requirements: reaching the start again is a cycle.
        let mut stack: Vec<u16> = vec![def.code];
        let mut seen: Vec<u16> = Vec::new();
        while let Some(code) = stack.pop() {
            let Some(node) = node_def(code, catalog) else {
                continue;
            };
            for requirement in node.requires {
                if let Requirement::Node { code: next, .. } = *requirement {
                    if next == def.code {
                        return Err(CatalogError::Cycle(def.code));
                    }
                    if !seen.contains(&next) {
                        seen.push(next);
                        stack.push(next);
                    }
                }
            }
        }
    }
    // Research has no requirements in this shape: it is observed from actions any player with
    // the pair unlocked can do, so no node can ever need the discovery it would itself open.
    let mut practice_seen = Vec::new();
    for def in catalog.practice {
        if usize::from(def.category) >= PRACTICE_CATEGORIES
            || practice_seen.contains(&def.category)
            || def.xp == 0
        {
            return Err(CatalogError::BadPractice(def.category));
        }
        practice_seen.push(def.category);
    }
    let mut milestone_bits = 0u8;
    for def in catalog.milestones {
        if def.bit.count_ones() != 1 || milestone_bits & def.bit != 0 {
            return Err(CatalogError::BadMilestone(def.bit));
        }
        milestone_bits |= def.bit;
    }
    let increasing = catalog.point_thresholds.windows(2).all(|w| w[0] < w[1]);
    if catalog.point_thresholds.is_empty()
        || catalog.point_thresholds[0] == 0
        || !increasing
        || catalog.point_step == 0
        || catalog.window_ticks == 0
        || catalog.falloff_percent.iter().any(|&p| p > 100)
    {
        return Err(CatalogError::BadThresholds);
    }
    Ok(())
}

/// Why a progress value or a progress request is not valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProgressError {
    // Invalid saved progress (decode and every change check it).
    UnknownNode,
    RankOutOfRange,
    MissingRequirement,
    PairLocked,
    Overspent,
    UnknownResearch,
    EvidenceOutOfRange,
    HintsOutOfRange,
    ConcludedWithoutEvidence,
    ConcludedWithoutExperience,
    WindowOutOfRange,
    RulesMismatch,
    UnknownMilestone,
    // Refused requests (preparations and observations).
    AlreadyOwned,
    RankSkipped,
    NotEnoughPoints,
    NotReady,
    AlreadyConcluded,
    HintKnown,
    HintSkipped,
    UnknownCategory,
    WrongActor,
    AlreadyClaimed,
}

fn pair_unlocked(state: &PlayerState, pair: Pair) -> bool {
    pair.metals()
        .iter()
        .all(|metal| state.metals[metal.index()].unlocked)
}

/// Every pair a pool charges is unlocked (knowledge needs none).
fn pool_unlocked(state: &PlayerState, pool: Pool) -> bool {
    match pool {
        Pool::Pair(pair) => pair_unlocked(state, pair),
        Pool::Bridge(a, b) => pair_unlocked(state, a) && pair_unlocked(state, b),
        Pool::Knowledge => true,
    }
}

/// Checks a progress against the catalog, the player's unlocks and the rules it explains.
pub fn validate_progress(
    progress: &Progress,
    state: &PlayerState,
    rules: &ReserveRules,
    catalog: &Catalog,
) -> Result<(), ProgressError> {
    for (&code, &rank) in &progress.nodes {
        let def = node_def(code, catalog).ok_or(ProgressError::UnknownNode)?;
        if rank == 0 || usize::from(rank) > def.ranks.len() {
            return Err(ProgressError::RankOutOfRange);
        }
        if !requirements_met(progress, def) {
            return Err(ProgressError::MissingRequirement);
        }
        if !pool_unlocked(state, def.pool) {
            return Err(ProgressError::PairLocked);
        }
    }
    // A window counts at most its falloff's actions (`apply_practice` stops counting there),
    // and an unused window was never opened.
    if progress.windows.iter().any(|window| {
        usize::from(window.count) > catalog.falloff_percent.len()
            || (window.count == 0 && window.start != 0)
    }) {
        return Err(ProgressError::WindowOutOfRange);
    }
    // Windows of categories the catalog does not define yet (reserved since schema 4) are
    // never opened.
    if progress.windows.iter().enumerate().any(|(i, window)| {
        *window != PracticeWindow::default()
            && !catalog
                .practice
                .iter()
                .any(|def| usize::from(def.category) == i)
    }) {
        return Err(ProgressError::WindowOutOfRange);
    }
    for (&code, research) in &progress.research {
        let def = research_def(code, catalog).ok_or(ProgressError::UnknownResearch)?;
        // Evidence and conclusions are only observed with the pair unlocked, and a conclusion
        // brought its experience (hints alone need nothing).
        if (research.evidence != 0 || research.concluded) && !pair_unlocked(state, def.pair) {
            return Err(ProgressError::PairLocked);
        }
        if research.concluded && progress.pair_xp(def.pair) < def.pair_xp {
            return Err(ProgressError::ConcludedWithoutExperience);
        }
        if research.evidence & !def.evidence != 0 {
            return Err(ProgressError::EvidenceOutOfRange);
        }
        if research.hints > def.hints {
            return Err(ProgressError::HintsOutOfRange);
        }
        if research.concluded && research.evidence.count_ones() < u32::from(def.needed) {
            return Err(ProgressError::ConcludedWithoutEvidence);
        }
    }
    if progress.milestones & !milestone_mask(catalog) != 0 {
        return Err(ProgressError::UnknownMilestone);
    }
    // A claimed milestone unlocked its pair in the same transaction, and unlocks are kept.
    if catalog.milestones.iter().any(|def| {
        progress.claimed(def.bit) && def.unlocks.is_some_and(|pair| !pair_unlocked(state, pair))
    }) {
        return Err(ProgressError::PairLocked);
    }
    let pools = [
        Pool::Pair(Pair::IronSteel),
        Pool::Pair(Pair::TinPewter),
        Pool::Pair(Pair::ZincBrass),
        Pool::Pair(Pair::CopperBronze),
        Pool::Knowledge,
    ];
    if pools
        .iter()
        .any(|&pool| progress.spent(pool, catalog) > progress.earned(pool, catalog))
    {
        return Err(ProgressError::Overspent);
    }
    if rules.reduction_milli != progress.effect(NodeEffect::ReductionMilli, catalog)
        || rules.capacity_bonus_milli != progress.effect(NodeEffect::CapacityBonusMilli, catalog)
    {
        return Err(ProgressError::RulesMismatch);
    }
    Ok(())
}

/// Iron and steel's force rules for a player with `progress`: `base` (burning or flared) with
/// the reach, acceleration and push-below gain of the nodes owned.
pub fn tuned_force(base: &ForceRules, progress: &Progress, catalog: &Catalog) -> ForceRules {
    let reach = f64::from(
        progress.effect(NodeEffect::ReachBlocks, catalog)
            + progress.effect(NodeEffect::OuterReachBlocks, catalog),
    );
    let accel = f64::from(progress.effect(NodeEffect::AccelPercent, catalog));
    let below = f64::from(progress.effect(NodeEffect::PushBelowPercent, catalog));
    ForceRules {
        range: base.range + reach,
        accel: base.accel * (100.0 + accel) / 100.0,
        push_below_gain: base.push_below_gain * (100.0 + below) / 100.0,
        ..*base
    }
}

/// [`tuned_force`] with what the player has lit: the iron/steel–tin/pewter bridge adds its
/// push off an anchor below the feet while pewter burns (P8).
pub fn tuned_force_lit(
    base: &ForceRules,
    progress: &Progress,
    state: &PlayerState,
    catalog: &Catalog,
) -> ForceRules {
    let rules = tuned_force(base, progress, catalog);
    if state.metals[crate::Metal::Pewter.index()].burn == crate::BurnState::Off {
        return rules;
    }
    let body = f64::from(progress.effect(NodeEffect::SteelBodyPercent, catalog));
    ForceRules {
        push_below_gain: rules.push_below_gain * (100.0 + body) / 100.0,
        ..rules
    }
}

/// What an observation did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observed {
    /// Practice experience gained by action number `count` of its window.
    Practice { category: u8, xp: u32, count: u8 },
    /// New evidence for a research; `ready` once there is enough to conclude.
    Evidence { research: u16, bit: u8, ready: bool },
    /// Nothing new: evidence already seen, research concluded, or a window already spent.
    Nothing,
}

/// The experience an action of `def` gives as action number `count + 1` in its window.
pub(crate) fn practice_xp(def: &PracticeDef, count: u8, catalog: &Catalog) -> u32 {
    let percent = catalog
        .falloff_percent
        .get(usize::from(count))
        .copied()
        .unwrap_or(0);
    def.xp * u32::from(percent) / 100
}

/// Applies one practice action at `game_time` (on a copy: the caller validates and commits).
pub(crate) fn apply_practice(
    progress: &mut Progress,
    def: &PracticeDef,
    game_time: u64,
    catalog: &Catalog,
) -> Observed {
    let window = &mut progress.windows[usize::from(def.category)];
    // A window opens with its first action. One that ended, or a game time before its start
    // (another save's clock), opens anew.
    if window.count == 0
        || game_time < window.start
        || game_time - window.start >= catalog.window_ticks
    {
        *window = PracticeWindow {
            start: game_time,
            count: 0,
        };
    }
    if usize::from(window.count) >= catalog.falloff_percent.len() {
        return Observed::Nothing;
    }
    let xp = practice_xp(def, window.count, catalog);
    window.count += 1;
    let count = window.count;
    let slot = &mut progress.pair_xp[pair_index(def.pair)];
    *slot = slot.saturating_add(xp);
    Observed::Practice {
        category: def.category,
        xp,
        count,
    }
}

pub(crate) fn apply_evidence(
    progress: &mut Progress,
    def: &ResearchDef,
    bit: u8,
) -> Result<Observed, ProgressError> {
    if bit.count_ones() != 1 || bit & def.evidence == 0 {
        return Err(ProgressError::EvidenceOutOfRange);
    }
    let entry = progress.research.entry(def.code).or_default();
    if entry.concluded || entry.evidence & bit != 0 {
        return Ok(Observed::Nothing);
    }
    entry.evidence |= bit;
    Ok(Observed::Evidence {
        research: def.code,
        bit,
        ready: entry.evidence.count_ones() >= u32::from(def.needed),
    })
}

pub(crate) fn check_purchase(
    progress: &Progress,
    state: &PlayerState,
    code: u16,
    rank: u8,
    catalog: &Catalog,
) -> Result<&'static NodeDef, ProgressError> {
    let def = node_def(code, catalog).ok_or(ProgressError::UnknownNode)?;
    if rank == 0 || usize::from(rank) > def.ranks.len() {
        return Err(ProgressError::RankOutOfRange);
    }
    let owned = progress.rank(code);
    if owned >= rank {
        return Err(ProgressError::AlreadyOwned);
    }
    if owned + 1 != rank {
        return Err(ProgressError::RankSkipped);
    }
    if !pool_unlocked(state, def.pool) {
        return Err(ProgressError::PairLocked);
    }
    if !requirements_met(progress, def) {
        return Err(ProgressError::MissingRequirement);
    }
    let cost = u32::from(def.ranks[usize::from(rank) - 1].cost);
    if progress.available(def.pool, catalog) < cost {
        return Err(ProgressError::NotEnoughPoints);
    }
    Ok(def)
}

pub(crate) fn apply_conclusion(
    progress: &mut Progress,
    state: &PlayerState,
    code: u16,
    catalog: &Catalog,
) -> Result<(), ProgressError> {
    let def = research_def(code, catalog).ok_or(ProgressError::UnknownResearch)?;
    if !pair_unlocked(state, def.pair) {
        return Err(ProgressError::PairLocked);
    }
    let entry = progress.research.entry(code).or_default();
    if entry.concluded {
        return Err(ProgressError::AlreadyConcluded);
    }
    if entry.evidence.count_ones() < u32::from(def.needed) {
        return Err(ProgressError::NotReady);
    }
    entry.concluded = true;
    let slot = &mut progress.pair_xp[pair_index(def.pair)];
    *slot = slot.saturating_add(def.pair_xp);
    Ok(())
}

/// Claims milestone `bit` (on a copy: the caller validates and commits).
pub(crate) fn apply_claim(
    progress: &mut Progress,
    bit: u8,
    catalog: &Catalog,
) -> Result<&'static MilestoneDef, ProgressError> {
    let def = milestone_def(bit, catalog).ok_or(ProgressError::UnknownMilestone)?;
    if progress.claimed(bit) {
        return Err(ProgressError::AlreadyClaimed);
    }
    progress.milestones |= bit;
    Ok(def)
}

pub(crate) fn apply_hint(
    progress: &mut Progress,
    code: u16,
    index: u8,
    catalog: &Catalog,
) -> Result<(), ProgressError> {
    let def = research_def(code, catalog).ok_or(ProgressError::UnknownResearch)?;
    if index == 0 || index > def.hints {
        return Err(ProgressError::HintsOutOfRange);
    }
    let entry = progress.research.entry(code).or_default();
    if index <= entry.hints {
        return Err(ProgressError::HintKnown);
    }
    if index != entry.hints + 1 {
        return Err(ProgressError::HintSkipped);
    }
    entry.hints = index;
    Ok(())
}

/// How the notebook shows a node to a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NodeStatus {
    /// Its pair is locked or a requirement is missing.
    Locked,
    /// The next rank can be bought now.
    Available,
    /// The next rank is open but costs more than the points left.
    TooExpensive,
    /// Every rank is owned.
    Owned,
}

/// The status of `def` for a player with `progress` (`unlocked` answers whether a pair is).
pub fn node_status(
    progress: &Progress,
    def: &NodeDef,
    unlocked: impl Fn(Pair) -> bool,
    catalog: &Catalog,
) -> NodeStatus {
    let owned = usize::from(progress.rank(def.code));
    if owned >= def.ranks.len() {
        return NodeStatus::Owned;
    }
    let pair_ok = match def.pool {
        Pool::Pair(pair) => unlocked(pair),
        Pool::Bridge(a, b) => unlocked(a) && unlocked(b),
        Pool::Knowledge => true,
    };
    if !pair_ok || !requirements_met(progress, def) {
        return NodeStatus::Locked;
    }
    if progress.available(def.pool, catalog) >= u32::from(def.ranks[owned].cost) {
        NodeStatus::Available
    } else {
        NodeStatus::TooExpensive
    }
}

/// Whether a research has enough evidence to be concluded (and is not yet).
pub fn research_ready(progress: &Progress, def: &ResearchDef) -> bool {
    let entry = progress.research(def.code);
    !entry.concluded && entry.evidence.count_ones() >= u32::from(def.needed)
}

#[cfg(test)]
mod bridge_tests {
    use super::*;
    use crate::{PlayerId, WorldId};

    const BRIDGE: u16 = 24;
    static NODES: [NodeDef; 2] = [
        NodeDef {
            code: 40,
            key: "tp",
            pool: Pool::Pair(Pair::TinPewter),
            effect: NodeEffect::ReachBlocks,
            ranks: &[Rank { cost: 1, value: 1 }],
            requires: &[],
        },
        NodeDef {
            code: BRIDGE,
            key: "bridge",
            pool: Pool::Bridge(Pair::IronSteel, Pair::TinPewter),
            effect: NodeEffect::AccelPercent,
            ranks: &[Rank { cost: 2, value: 5 }],
            requires: &[],
        },
    ];

    fn catalog() -> Catalog {
        Catalog {
            nodes: &NODES,
            ..CATALOG
        }
    }

    fn state(unlock: &[Pair]) -> PlayerState {
        let mut state = PlayerState::new(PlayerId::new("p"), WorldId::new("w"));
        for pair in unlock {
            for metal in pair.metals() {
                state.metals[metal.index()].unlocked = true;
            }
        }
        state
    }

    /// 2 points in iron/steel (250 XP) and 3 in tin/pewter (450).
    fn progress() -> Progress {
        Progress::from_parts([250, 450, 0, 0], vec![], vec![], 0)
    }

    // Catches a bridge charged to one pair only, or to none.
    #[test]
    fn a_bridge_costs_its_price_in_each_of_its_two_pairs() {
        let catalog = catalog();
        let state = state(&[Pair::IronSteel, Pair::TinPewter]);
        let mut progress = progress();
        let bridge = Pool::Bridge(Pair::IronSteel, Pair::TinPewter);
        assert_eq!(progress.available(bridge, &catalog), 2);
        check_purchase(&progress, &state, BRIDGE, 1, &catalog).unwrap();
        progress.nodes.insert(BRIDGE, 1);
        assert_eq!(progress.spent(Pool::Pair(Pair::IronSteel), &catalog), 2);
        assert_eq!(progress.spent(Pool::Pair(Pair::TinPewter), &catalog), 2);
        assert_eq!(progress.available(Pool::Pair(Pair::IronSteel), &catalog), 0);
        assert_eq!(progress.available(Pool::Pair(Pair::TinPewter), &catalog), 1);
        assert_eq!(progress.spent(Pool::Knowledge, &catalog), 0);
    }

    // Catches a bridge bought with one pair's points while the other has too few.
    #[test]
    fn a_bridge_needs_points_and_the_unlock_of_both_pairs() {
        let catalog = catalog();
        let both = state(&[Pair::IronSteel, Pair::TinPewter]);
        let poor = Progress::from_parts([100, 450, 0, 0], vec![], vec![], 0);
        assert_eq!(
            check_purchase(&poor, &both, BRIDGE, 1, &catalog),
            Err(ProgressError::NotEnoughPoints)
        );
        let one = state(&[Pair::IronSteel]);
        assert_eq!(
            check_purchase(&progress(), &one, BRIDGE, 1, &catalog),
            Err(ProgressError::PairLocked)
        );
        let status = node_status(&progress(), &NODES[1], |p| p == Pair::IronSteel, &catalog);
        assert_eq!(status, NodeStatus::Locked);
    }

    // Catches the pair spending of a bridge escaping the overspend check of a save.
    #[test]
    fn a_bridge_counts_against_each_pair_when_a_save_is_checked() {
        let catalog = catalog();
        let state = state(&[Pair::IronSteel, Pair::TinPewter]);
        let rules = crate::ReserveRules {
            consumption_milli_per_tick: [10; 8],
            base_capacity_milli: [100_000; 8],
            reduction_milli: 0,
            capacity_bonus_milli: 0,
        };
        let owned = Progress::from_parts([100, 450, 0, 0], vec![(BRIDGE, 1)], vec![], 0);
        assert_eq!(
            validate_progress(&owned, &state, &rules, &catalog),
            Err(ProgressError::Overspent)
        );
        let paid = Progress::from_parts([250, 450, 0, 0], vec![(BRIDGE, 1)], vec![], 0);
        assert_eq!(validate_progress(&paid, &state, &rules, &catalog), Ok(()));
    }

    #[test]
    fn bridges_join_neighbouring_sectors_only() {
        assert!(neighbours(Pair::IronSteel, Pair::TinPewter));
        assert!(neighbours(Pair::TinPewter, Pair::CopperBronze));
        assert!(neighbours(Pair::CopperBronze, Pair::ZincBrass));
        assert!(neighbours(Pair::ZincBrass, Pair::IronSteel));
        assert!(!neighbours(Pair::IronSteel, Pair::CopperBronze));
        assert!(!neighbours(Pair::TinPewter, Pair::ZincBrass));
        assert!(!neighbours(Pair::IronSteel, Pair::IronSteel));
        static DIAGONAL: [NodeDef; 1] = [NodeDef {
            pool: Pool::Bridge(Pair::TinPewter, Pair::ZincBrass),
            ..NODES[1]
        }];
        let catalog = Catalog {
            nodes: &DIAGONAL,
            ..CATALOG
        };
        assert_eq!(
            validate_catalog(&catalog),
            Err(CatalogError::BadBridge(BRIDGE))
        );
    }
}
