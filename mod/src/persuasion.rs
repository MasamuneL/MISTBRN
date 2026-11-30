//! Persuasion (P8), server side: with brass lit, the villager or wandering trader in the view
//! sells cheaper to that player, only in offers paid with emeralds.
//!
//! The discount exists only while that player's trade is open (the game lets one player trade
//! with a seller at a time): `entity_interact` says who was clicked, `player_container_open`
//! that the trade opened, and the level's pass writes the special prices and takes them back
//! once it closes. Each written price is kept with the game's own: a price the game changed
//! meanwhile is its own again and is never put back over.
//!
//! What a save in the middle of a trade keeps heals at the next opening: the game works a
//! villager's special prices out again when a trade opens; a wandering trader's are always zero
//! in the game, so they are put to zero here, with brass or without.
use crate::bridge::Session;
use crate::zinc_brass::{alive, gaze, kind, lit, near};
use allomancy_core::{
    CATALOG, Influence, Metal, ZB_IMMUNITY, ZincBrass, is_persuadable, persuaded_special,
};
use mod_api::{EntityRef, Host, LevelRef, MerchantOffer, MerchantRef, PlayerRef, ServerHost};
use std::collections::BTreeMap;

const TRADER: &str = "minecraft:wandering_trader";
const EMERALD: &str = "minecraft:emerald";
/// The seller a player clicked is looked for this close to them.
const SELLER_SEARCH: f64 = 16.0;

/// A seller under one player's brass.
struct Hold {
    entity: EntityRef,
    level: LevelRef,
    player: u128,
    influence: Influence,
    after: u64,
    percent: u32,
    ending: Option<&'static str>,
}

impl Hold {
    fn live(&self, tick: u64) -> bool {
        self.ending.is_none() && self.influence.active(self.after, tick)
    }
}

/// One offer's special price as the game had it, and as this module left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Price {
    own: i32,
    written: i32,
}

/// The game's own special price now: a value that is not the one written is the game's.
fn own_price(known: Option<Price>, current: i32) -> i32 {
    match known {
        Some(price) if price.written == current => price.own,
        _ => current,
    }
}

/// A player's open trade.
struct Trade {
    seller: u32,
    /// Found by the first pass of its level.
    found: Option<(EntityRef, LevelRef)>,
    prices: Vec<Price>,
    /// Closed, and the seller opened again before its prices went back: the game has worked a
    /// villager's out again (a wandering trader's still have to go back).
    reopened: bool,
    /// The game refused to take a price back (logged once; tried again every pass).
    refused: bool,
}

#[derive(Default)]
pub(crate) struct Persuasion {
    clicked: BTreeMap<u128, u32>,
    trades: BTreeMap<u128, Trade>,
    /// Closed trades whose prices go back on their level's next pass.
    closing: Vec<Trade>,
    /// Closes still to come for trades another menu replaced (the open is told first).
    replaced: BTreeMap<u128, u32>,
    holds: Vec<Hold>,
    /// Seller id → the tick it stops ignoring brass, for every player.
    immune: BTreeMap<u32, u64>,
    tick: u64,
}

impl Persuasion {
    pub(crate) fn begin(&mut self, tick: u64) {
        self.tick = tick;
        // The trade opens within the click itself: an older click opened none.
        self.clicked.clear();
        self.immune.retain(|_, until| *until > tick);
    }

    pub(crate) fn clicked(&mut self, player: u128, seller: u32) {
        self.clicked.insert(player, seller);
    }

    pub(crate) fn opened(&mut self, player: u128, menu: &str) {
        if let Some(trade) = self.trades.remove(&player) {
            self.closing.push(trade);
            *self.replaced.entry(player).or_default() += 1;
        }
        if let Some(seller) = self.clicked.remove(&player)
            && menu == "minecraft:merchant"
        {
            for trade in self.closing.iter_mut().filter(|t| t.seller == seller) {
                trade.reopened = true;
            }
            let trade = Trade {
                seller,
                found: None,
                prices: Vec::new(),
                reopened: false,
                refused: false,
            };
            self.trades.insert(player, trade);
        }
    }

    /// The close settles the prices at once: a player who crosses a portal with the trade open
    /// closes it before leaving, and afterwards the game refuses the write (seen in the game).
    pub(crate) fn closed(&mut self, host: &mut dyn ServerHost, player: u128) {
        if let Some(mut trade) = self.take_closed(player)
            && (trade.found.is_some_and(|(_, at)| !at.in_place(host))
                || !restore(host, &mut trade, self.tick))
        {
            self.closing.push(trade);
        }
    }

    /// The trade a close ends; none when it is the close of one another menu replaced.
    fn take_closed(&mut self, player: u128) -> Option<Trade> {
        if let Some(left) = self.replaced.get_mut(&player) {
            *left -= 1;
            if *left == 0 {
                self.replaced.remove(&player);
            }
            return None;
        }
        self.trades.remove(&player)
    }

    /// Death, dimension change, login, logout, respawn: everything the player gave ends.
    pub(crate) fn clear(&mut self, player: u128, reason: &'static str) {
        for hold in self.holds.iter_mut().filter(|h| h.player == player) {
            hold.ending.get_or_insert(reason);
        }
        self.closing.extend(self.trades.remove(&player));
        self.clicked.remove(&player);
        self.replaced.remove(&player);
    }

    pub(crate) fn logged_out(&mut self, player: u128) {
        self.clear(player, "logout");
    }

    pub(crate) fn tick_level(
        &mut self,
        host: &mut dyn ServerHost,
        session: &Session,
        level: LevelRef,
    ) {
        if !level.in_place(host) {
            return;
        }
        let mut here = host.players().server_players();
        let read: &dyn Host = host;
        here.retain(|player| player.level(read) == Some(level));
        self.end_holds(read, level);
        for &player in &here {
            self.look(read, session, level, player);
        }
        self.put_back(host, level);
        for &player in &here {
            self.price(host, level, player);
        }
    }

    fn end_holds(&mut self, host: &dyn Host, level: LevelRef) {
        let tick = self.tick;
        let mut ended = Vec::new();
        self.holds.retain(|hold| {
            if hold.level != level {
                return true;
            }
            let gone = !alive(host, hold.entity);
            if !gone && hold.live(tick) {
                return true;
            }
            let reason = match hold.ending {
                _ if gone => "gone",
                Some(reason) => reason,
                None => "time",
            };
            ended.push((hold.entity.id(), reason));
            false
        });
        for (id, reason) in ended {
            if reason == "time" {
                self.immune.insert(id, tick + ZB_IMMUNITY);
                // Immune for every player: another player's hold on it ends with this one.
                for hold in self.holds.iter_mut().filter(|h| h.entity.id() == id) {
                    hold.ending.get_or_insert("immune");
                }
            }
            eprintln!("MISTBRN event=persuade_end entity={id} reason={reason} tick={tick}");
        }
    }

    /// The seller in the view of a player with brass lit.
    fn look(&mut self, host: &dyn Host, session: &Session, level: LevelRef, player: PlayerRef) {
        let tick = self.tick;
        let uuid = player.uuid();
        let Some(saved) = session.saved(uuid) else {
            return;
        };
        let rules = ZincBrass::new(saved.progress(), &CATALOG);
        let brass = lit(saved.state().metals[Metal::Brass.index()].burn);
        for hold in self.holds.iter_mut().filter(|h| h.player == uuid) {
            hold.after = rules.persuasion_after();
            hold.percent = rules.discount(brass == Some(true));
            if brass.is_none() {
                hold.influence.released.get_or_insert(tick);
            }
        }
        let Some(flared) = brass else {
            return;
        };
        // Trading with a seller is looking at them, whatever crosses the view meanwhile.
        let trading = self.trades.get(&uuid).map(|trade| trade.seller);
        let seen = self
            .holds
            .iter()
            .find(|h| h.player == uuid && Some(h.entity.id()) == trading && h.live(tick))
            .map(|h| h.entity)
            .or_else(|| gaze(host, level, player.entity(), rules.range(false, flared)));
        // The view moved on, to another creature or to none: the previous seller keeps its
        // `after`.
        for hold in self
            .holds
            .iter_mut()
            .filter(|h| h.player == uuid && Some(h.entity) != seen)
        {
            hold.influence.released.get_or_insert(tick);
        }
        let Some(target) = seen else {
            return;
        };
        let target_kind = kind(host, target);
        if !is_persuadable(&target_kind) {
            return;
        }
        if let Some(hold) = self
            .holds
            .iter_mut()
            .find(|h| h.player == uuid && h.entity == target && h.ending.is_none())
        {
            hold.influence.released = None;
            return;
        }
        if self.immune.contains_key(&target.id()) {
            return;
        }
        let percent = rules.discount(flared);
        self.holds.push(Hold {
            entity: target,
            level,
            player: uuid,
            influence: Influence {
                started: tick,
                released: None,
                boss: false,
            },
            after: rules.persuasion_after(),
            percent,
            ending: None,
        });
        eprintln!(
            "MISTBRN event=persuade entity={} kind={target_kind} percent={percent} tick={tick}",
            target.id()
        );
    }

    /// Closed trades the close itself could not settle: the game's own prices again.
    fn put_back(&mut self, host: &mut dyn ServerHost, level: LevelRef) {
        for mut trade in std::mem::take(&mut self.closing) {
            let here = trade.found.is_none_or(|(_, at)| at == level);
            if !here || !restore(host, &mut trade, self.tick) {
                self.closing.push(trade);
            }
        }
    }

    /// The player's open trade: each emerald offer's special price, as their brass wants it.
    fn price(&mut self, host: &mut dyn ServerHost, level: LevelRef, player: PlayerRef) {
        let tick = self.tick;
        let uuid = player.uuid();
        let Some(trade) = self.trades.get_mut(&uuid) else {
            return;
        };
        let first = trade.found.is_none();
        if first {
            let read: &dyn Host = host;
            let seller = player.entity().position(read).and_then(|at| {
                near(read, level, at, SELLER_SEARCH)
                    .into_iter()
                    .find(|e| e.id() == trade.seller)
            });
            let Some(entity) = seller else {
                return;
            };
            trade.found = Some((entity, level));
        }
        let Some((entity, at)) = trade.found else {
            return;
        };
        if at != level {
            return;
        }
        let Some(merchant) = host.merchant(entity) else {
            return;
        };
        let read: &dyn Host = host;
        let resets = first && kind(read, entity) == TRADER;
        let percent = self
            .holds
            .iter()
            .find(|h| h.player == uuid && h.entity == entity && h.live(tick))
            .map(|h| h.percent);
        let mut prices = Vec::new();
        for (index, offer) in offers(host, merchant).into_iter().enumerate() {
            let current = offer.special_price_diff;
            let own = if resets {
                0
            } else {
                own_price(trade.prices.get(index).copied(), current)
            };
            let want = percent.map_or(own, |percent| wanted(host, &offer, own, percent));
            let mut written = want;
            if want != current {
                let ok = write(host, merchant, index, offer, want);
                if !ok {
                    written = current;
                }
                eprintln!(
                    "MISTBRN event=price entity={} index={index} own={own} special={want} percent={} ok={ok}",
                    entity.id(),
                    percent.unwrap_or(0)
                );
            }
            prices.push(Price { own, written });
        }
        trade.prices = prices;
    }
}

/// Puts the game's own prices back in a closed trade. False when the game refused one: it is
/// tried again on a later pass.
fn restore(host: &mut dyn ServerHost, trade: &mut Trade, tick: u64) -> bool {
    // Never reached by a pass: nothing was written.
    let Some((entity, level)) = trade.found else {
        return true;
    };
    let read: &dyn Host = host;
    if trade.reopened && kind(read, entity) != TRADER {
        return true;
    }
    // Gone or unloaded: what its save keeps heals at the next opening.
    let Some(merchant) = host.merchant(entity) else {
        eprintln!(
            "MISTBRN event=price_probe entity={} merchant=none",
            entity.id()
        );
        return true;
    };
    // Probe: a reference looked up again by its place, and how the game answers each write.
    let read: &dyn Host = host;
    let at = entity.position(read);
    let fresh = at.and_then(|at| {
        near(read, level, at, 1.0)
            .into_iter()
            .find(|e| e.id() == entity.id())
    });
    let players = host.players().server_players().len();
    if trade.refused && tick.is_multiple_of(20) {
        for (index, mut offer) in offers(host, merchant).into_iter().enumerate() {
            let own = own_price(trade.prices.get(index).copied(), offer.special_price_diff);
            offer.special_price_diff = own;
            let old = merchant.set_offer(host, index as u32, offer.clone());
            let again = fresh
                .and_then(|e| host.merchant(e))
                .map(|m| m.set_offer(host, index as u32, offer));
            let read: &dyn Host = host;
            eprintln!(
                "MISTBRN event=price_probe entity={} tick={tick} at={at:?} fresh={} same={} old={old:?} again={again:?} in_place={} trading={} players={players}",
                entity.id(),
                fresh.is_some(),
                fresh == Some(entity),
                level.in_place(read),
                merchant.trading_player(read).is_some()
            );
        }
    }
    let mut settled = true;
    for (index, offer) in offers(host, merchant).into_iter().enumerate() {
        let current = offer.special_price_diff;
        let own = own_price(trade.prices.get(index).copied(), current);
        if own == current {
            continue;
        }
        let ok = write(host, merchant, index, offer, own);
        settled &= ok;
        if ok || !trade.refused {
            let read: &dyn Host = host;
            eprintln!(
                "MISTBRN event=price_back entity={} index={index} special={own} ok={ok} in_place={} alive={} offers={:?}",
                entity.id(),
                level.in_place(read),
                alive(read, entity),
                merchant.offers(read).map(|o| o.len())
            );
        }
    }
    trade.refused |= !settled;
    settled
}

fn offers(host: &dyn Host, merchant: MerchantRef) -> Vec<MerchantOffer> {
    merchant.offers(host).unwrap_or_default()
}

fn wanted(host: &dyn Host, offer: &MerchantOffer, own: i32, percent: u32) -> i32 {
    let cost = &offer.base_cost_a.stack;
    if cost.item().id(host) != EMERALD {
        return own;
    }
    persuaded_special(
        cost.count(),
        offer.demand,
        offer.price_multiplier,
        own,
        host.max_stack_size(cost.item()).unwrap_or(64),
        percent,
    )
}

fn write(
    host: &mut dyn ServerHost,
    merchant: MerchantRef,
    index: usize,
    mut offer: MerchantOffer,
    special: i32,
) -> bool {
    offer.special_price_diff = special;
    u32::try_from(index)
        .is_ok_and(|index| matches!(merchant.set_offer(host, index, offer), Ok(true)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAYER: u128 = 7;

    // Catches a discount taken for the game's price, or put back over one the game changed.
    #[test]
    fn a_price_the_game_changed_is_its_own() {
        let known = Some(Price {
            own: -5,
            written: -12,
        });
        assert_eq!(own_price(known, -12), -5);
        assert_eq!(own_price(known, 0), 0);
        assert_eq!(own_price(None, -3), -3);
    }

    // Catches a trade taken from a stale click, and one menu's close ending the next one's trade.
    #[test]
    fn trades_follow_the_menus() {
        let mut p = Persuasion::default();
        p.clicked(PLAYER, 40);
        p.begin(1);
        p.opened(PLAYER, "minecraft:merchant");
        assert!(p.trades.is_empty());
        p.clicked(PLAYER, 40);
        p.opened(PLAYER, "minecraft:merchant");
        assert_eq!(p.trades[&PLAYER].seller, 40);
        // Another seller's trade replaces it: its open is told before the old one's close.
        p.clicked(PLAYER, 41);
        p.opened(PLAYER, "minecraft:merchant");
        assert!(p.take_closed(PLAYER).is_none());
        assert_eq!(p.trades[&PLAYER].seller, 41);
        assert_eq!(p.closing.len(), 1);
        let last = p.take_closed(PLAYER).unwrap();
        assert_eq!(last.seller, 41);
        p.closing.push(last);
        assert!(p.trades.is_empty());
        assert_eq!(p.closing.len(), 2);
        // The same seller again: its pending return is marked, not lost.
        p.clicked(PLAYER, 40);
        p.opened(PLAYER, "minecraft:chest");
        assert!(p.trades.is_empty());
        p.clicked(PLAYER, 40);
        p.opened(PLAYER, "minecraft:merchant");
        p.clear(PLAYER, "death");
        assert!(p.trades.is_empty());
        let mut pending: Vec<u32> = p.closing.iter().map(|t| t.seller).collect();
        pending.sort_unstable();
        assert_eq!(pending, [40, 40, 41]);
        assert!(p.closing.iter().any(|t| t.seller == 40 && t.reopened));
        assert!(!p.closing.iter().any(|t| t.seller == 41 && t.reopened));
    }
}
