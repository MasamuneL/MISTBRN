//! Spike (P8 persuasion): what the game does with offers a mod writes. Test runs only, removed
//! once the design is settled.
use mod_api::{Host, LevelRef, ServerHost};
use std::collections::BTreeMap;

const NEAR: f64 = 8.0;

#[derive(Default)]
pub(crate) struct Spike {
    /// Discounts asked for, in percent (over 100: only a fresh line with the offers), for the merchants near that player.
    asked: Vec<(u128, u32)>,
    /// The offers last logged for each merchant.
    seen: BTreeMap<u32, String>,
}

impl Spike {
    pub(crate) fn ask(&mut self, uuid: u128, percent: u32) {
        self.asked.push((uuid, percent));
    }

    pub(crate) fn tick_level(&mut self, host: &mut dyn ServerHost, level: LevelRef) {
        let read: &dyn Host = host;
        if !level.in_place(read) {
            return;
        }
        for player in host.players().server_players() {
            let read: &dyn Host = host;
            if player.level(read) != Some(level) {
                continue;
            }
            let Some(at) = player.entity().position(read) else {
                continue;
            };
            let asked: Vec<u32> = self
                .asked
                .iter()
                .filter(|(uuid, _)| *uuid == player.uuid())
                .map(|&(_, percent)| percent)
                .collect();
            self.asked.retain(|(uuid, _)| *uuid != player.uuid());
            let around = level
                .entities_in(read, at.map(|v| v - NEAR), at.map(|v| v + NEAR))
                .unwrap_or_default();
            for entity in around {
                let Some(merchant) = host.merchant(entity) else {
                    continue;
                };
                let mut read_asked = false;
                for &percent in &asked {
                    if percent > 100 {
                        read_asked = true;
                        continue;
                    }
                    eprintln!(
                        "MISTBRN event=spike_asked entity={} offers={:?}",
                        entity.id(),
                        merchant.offers(host).map(|o| o.len())
                    );
                    let read: &dyn Host = host;
                    for (index, mut offer) in merchant
                        .offers(read)
                        .unwrap_or_default()
                        .into_iter()
                        .enumerate()
                    {
                        let base = i64::from(offer.base_cost_a.stack.count());
                        let off = base * i64::from(percent) / 100;
                        offer.special_price_diff = -i32::try_from(off).unwrap_or(0);
                        let written =
                            merchant.set_offer(host, u32::try_from(index).unwrap_or(0), offer);
                        eprintln!(
                            "MISTBRN event=spike_write entity={} index={index} percent={percent} ok={}",
                            entity.id(),
                            matches!(written, Ok(true))
                        );
                    }
                }
                let read: &dyn Host = host;
                let offers: Vec<String> = merchant
                    .offers(read)
                    .unwrap_or_default()
                    .iter()
                    .map(|o| {
                        format!(
                            "{}/{:?}/special={}/demand={}/uses={}",
                            o.base_cost_a.stack.count(),
                            o.cost_a_count(read),
                            o.special_price_diff,
                            o.demand,
                            o.uses
                        )
                    })
                    .collect();
                let line = format!(
                    "{} trading={}",
                    offers.join(","),
                    merchant.trading_player(read).is_some()
                );
                if read_asked {
                    eprintln!("MISTBRN event=spike_read entity={} {line}", entity.id());
                }
                if self.seen.get(&entity.id()) != Some(&line) {
                    eprintln!("MISTBRN event=spike_offers entity={} {line}", entity.id());
                    self.seen.insert(entity.id(), line);
                }
            }
        }
    }
}
