//! Markets and production. Prices are a pure function of stock; production
//! is a pure `Station -> Station`; trades are `World -> Result<World>`.

use crate::fp::MapExt;
use super::data::*;
use super::world::*;
use crate::fp::{map_vals, Pipe};

crate::tweaks! {
    pub struct Tweaks {
        /// Stock at which a good sells at its base price, units.
        target_stock: f32 = 150.0,
        /// Most a station holds of one good, units.
        max_stock: f32 = 900.0,
        /// Added to stock in the price formula, so an empty station's price stays finite, units.
        stock_cushion: f32 = 20.0,
        /// How steeply price follows scarcity (exponent).
        price_curve: f32 = 0.55,
        /// Cheapest price in a glut, times base price.
        price_floor: f32 = 0.4,
        /// Dearest price when scarce, times base price.
        price_ceiling: f32 = 3.0,
        /// Station markup when selling to you, times mid price.
        ask_markup: f32 = 1.08,
        /// What a station pays when buying from you, times mid price.
        bid_markdown: f32 = 0.92,
    }
}

pub fn stock(st: &Station, c: Commodity) -> f32 {
    st.stock.get(&c).copied().unwrap_or(0.0)
}

// DECISION stock-driven-prices [deliberate]: A station's price for a good depends only on how much it holds: dear when scarce, cheap in a glut, between 0.4x and 3x the base price around a target of 150 units. Stock is capped at 900. (tweaks: economy)
//   why: simple, readable price gradients that traders (NPC and player) can exploit and that recover on their own.
//   alt: prices that also respond to recent trade or to events.
/// Mid-market price: scarce goods are dear, gluts are cheap.
pub fn price(st: &Station, c: Commodity) -> f32 {
    let t = crate::tweak::tweaks();
    let Tweaks { target_stock, stock_cushion, price_curve, price_floor, price_ceiling, .. } = t.economy;
    let ratio = (target_stock / (stock(st, c) + stock_cushion)).powf(price_curve);
    c.base_price() * ratio.clamp(price_floor, price_ceiling)
}

// DECISION trade-spread [inferred]: Stations sell at 8% above mid-price and buy at 8% below. (tweaks: economy.ask_markup, economy.bid_markdown)
//   why: you can't profit by buying and selling at the same place.
/// What the station charges you per unit.
pub fn ask(st: &Station, c: Commodity) -> i64 {
    (price(st, c) * crate::tweak::tweaks().economy.ask_markup).ceil() as i64
}

/// What the station pays you per unit.
pub fn bid(st: &Station, c: Commodity) -> i64 {
    (price(st, c) * crate::tweak::tweaks().economy.bid_markdown).floor().max(1.0) as i64
}

pub fn adjust(st: Station, c: Commodity, delta: f32) -> Station {
    let v = (stock(&st, c) + delta).clamp(0.0, crate::tweak::tweaks().economy.max_stock);
    Station { stock: st.stock.update(c, v), ..st }
}

// DECISION all-or-nothing-recipes [inferred]: A recipe only runs when all its inputs are in stock and no output is full.
//   why: shortages ripple down the chain instead of production quietly running at partial rates.
fn run_recipe(st: Station, r: &Recipe) -> Station {
    let max_stock = crate::tweak::tweaks().economy.max_stock;
    let feasible = r.inputs.iter().all(|&(c, n)| stock(&st, c) >= n);
    let room = r.outputs.iter().all(|&(c, _)| stock(&st, c) < max_stock);
    if !(feasible && room) {
        return st;
    }
    st.fold_in(r.inputs.iter(), |s, &(c, n)| adjust(s, c, -n)).fold_in(r.outputs.iter(), |s, &(c, n)| adjust(s, c, n))
}

/// One economy tick for one station.
pub fn produce(st: Station) -> Station {
    let kind = st.kind;
    st.fold_in(kind.recipes().iter(), run_recipe)
}

pub fn economy(w: World, dt: f32) -> World {
    let t = w.timers.economy + dt;
    if t < crate::tweak::tweaks().world.econ_tick {
        return World { timers: Timers { economy: t, ..w.timers }, ..w };
    }
    World { stations: map_vals(w.stations, |_, s| produce(s)), timers: Timers { economy: t - crate::tweak::tweaks().world.econ_tick, ..w.timers }, ..w }
}

pub fn add_cargo(c: Cargo, item: Commodity, qty: i64) -> Cargo {
    let n = (c.get(&item).copied().unwrap_or(0) as i64 + qty).max(0) as u32;
    if n == 0 { c.without(&item) } else { c.update(item, n) }
}

pub fn held(s: &Ship, item: Commodity) -> u32 {
    s.cargo.get(&item).copied().unwrap_or(0)
}

#[derive(Debug, PartialEq)]
pub enum TradeError {
    NoFunds,
    NoStock,
    NoSpace,
    NotHeld,
}

// DECISION npcs-pay-their-way [inferred]: NPC traders spend and earn real credits from their own wallets, and every trade moves the station's stock, so NPC trade shapes the prices the player sees.
/// Buy (`qty > 0`) or sell (`qty < 0`) at a station. The player's wallet is
/// the player's; NPCs carry their own credits.
/// Buy (`qty` > 0) or sell. On failure the world comes back unchanged with
/// the reason, so callers keep ownership either way.
pub fn trade(w: World, ship: Id, station: Id, item: Commodity, qty: i64) -> Result<World, (World, TradeError)> {
    match check_trade(&w, ship, station, item, qty) {
        Ok((is_player, cost)) => Ok(w
            .with_ship(ship, |s| Ship { cargo: add_cargo(s.cargo, item, qty), credits: if is_player { s.credits } else { s.credits - cost }, ..s })
            .with_station(station, |st| adjust(st, item, -qty as f32))
            .pipe_if(is_player, |w| w.credit(-cost))),
        Err(e) => Err((w, e)),
    }
}

/// Whether a trade can go ahead: (buyer is the player, total cost).
fn check_trade(w: &World, ship: Id, station: Id, item: Commodity, qty: i64) -> Result<(bool, i64), TradeError> {
    let (Some(s), Some(st)) = (w.ships.get(&ship), w.stations.get(&station)) else { return Err(TradeError::NoStock) };
    let wallet = if s.is_player() { w.player.credits } else { s.credits };
    let cost = if qty > 0 { ask(st, item) * qty } else { bid(st, item) * qty };
    if qty > 0 {
        if cost > wallet {
            return Err(TradeError::NoFunds);
        }
        if stock(st, item) < qty as f32 {
            return Err(TradeError::NoStock);
        }
        if s.free_cargo() < qty as u32 {
            return Err(TradeError::NoSpace);
        }
    } else if (held(s, item) as i64) < -qty {
        return Err(TradeError::NotHeld);
    }
    Ok((s.is_player(), cost))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(kind: StationKind) -> Station {
        Station { id: 1, name: "T".into(), kind, faction: FactionId(1), system: SysId(0), pos: glam::Vec3::ZERO, rot: glam::Quat::IDENTITY, stock: Default::default() }
    }

    #[test]
    fn scarcity_raises_prices() {
        let empty = station(StationKind::Hub);
        let full = adjust(station(StationKind::Hub), Commodity::Food, 600.0);
        assert!(price(&empty, Commodity::Food) > price(&full, Commodity::Food) * 3.0);
        assert!(ask(&full, Commodity::Food) > bid(&full, Commodity::Food));
    }

    #[test]
    fn refinery_turns_ore_into_alloy() {
        let st = adjust(station(StationKind::Refinery), Commodity::Ore, 30.0);
        let st = (0..5).fold(st, |s, _| produce(s));
        assert_eq!(stock(&st, Commodity::Ore), 15.0);
        assert_eq!(stock(&st, Commodity::Alloy), 5.0);
    }
}
