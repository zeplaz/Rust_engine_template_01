//! Mass accounting for individually stored grades and products. Reservations keep
//! stock at the origin until a shipment is transferred or cancelled.

use std::collections::BTreeMap;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
#[derive(serde::Deserialize, serde::Serialize)]
pub enum CrudeGrade {
    LightSweet,
    LightSour,
    HeavySweet,
    HeavySour,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Product {
    Gasoline,
    Diesel,
    JetFuel,
    Residue,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Cargo {
    Crude(CrudeGrade),
    Product(Product),
}

/// An identifier unique among active shipments from the same inventory.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct ShipmentId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shipment {
    pub cargo: Cargo,
    pub kg: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InventoryError {
    ZeroMass,
    MassOverflow,
    InsufficientAvailable { requested: u64, available: u64 },
    DuplicateShipment(ShipmentId),
    UnknownShipment(ShipmentId),
}

#[derive(Clone, Debug, Default)]
struct Stock {
    on_hand: u64,
    reserved: u64,
}

/// Single inventory location. Every cargo has its own balance in whole kilograms.
#[derive(Clone, Debug, Default)]
pub struct PetroleumInventory {
    stocks: BTreeMap<Cargo, Stock>,
    shipments: BTreeMap<ShipmentId, Shipment>,
}

impl PetroleumInventory {
    pub fn on_hand(&self, cargo: Cargo) -> u64 {
        self.stocks.get(&cargo).map_or(0, |stock| stock.on_hand)
    }

    pub fn reserved(&self, cargo: Cargo) -> u64 {
        self.stocks.get(&cargo).map_or(0, |stock| stock.reserved)
    }

    pub fn available(&self, cargo: Cargo) -> u64 {
        self.on_hand(cargo) - self.reserved(cargo)
    }

    pub fn shipment(&self, id: ShipmentId) -> Option<Shipment> {
        self.shipments.get(&id).copied()
    }

    /// Physical mass at this location, including reserved stock exactly once.
    pub fn total_kg(&self) -> u128 {
        self.stocks.values().map(|stock| u128::from(stock.on_hand)).sum()
    }

    pub fn deposit(&mut self, cargo: Cargo, kg: u64) -> Result<(), InventoryError> {
        if kg == 0 {
            return Err(InventoryError::ZeroMass);
        }
        let new_balance = self.on_hand(cargo).checked_add(kg).ok_or(InventoryError::MassOverflow)?;
        self.stocks.entry(cargo).or_default().on_hand = new_balance;
        Ok(())
    }

    pub fn withdraw(&mut self, cargo: Cargo, kg: u64) -> Result<(), InventoryError> {
        self.require_available(cargo, kg)?;
        self.stock_mut(cargo).on_hand -= kg;
        Ok(())
    }

    pub fn reserve(&mut self, id: ShipmentId, cargo: Cargo, kg: u64) -> Result<(), InventoryError> {
        if self.shipments.contains_key(&id) {
            return Err(InventoryError::DuplicateShipment(id));
        }
        self.require_available(cargo, kg)?;
        self.stock_mut(cargo).reserved += kg;
        self.shipments.insert(id, Shipment { cargo, kg });
        Ok(())
    }

    pub fn cancel(&mut self, id: ShipmentId) -> Result<Shipment, InventoryError> {
        let shipment = self.shipments.remove(&id).ok_or(InventoryError::UnknownShipment(id))?;
        self.stock_mut(shipment.cargo).reserved -= shipment.kg;
        Ok(shipment)
    }

    /// Moves a reserved shipment intact. An unsuccessful transfer keeps the reservation.
    pub fn transfer(
        &mut self,
        id: ShipmentId,
        destination: &mut Self,
    ) -> Result<Shipment, InventoryError> {
        let shipment = self.shipment(id).ok_or(InventoryError::UnknownShipment(id))?;
        destination.deposit(shipment.cargo, shipment.kg)?;
        let origin = self.stock_mut(shipment.cargo);
        origin.reserved -= shipment.kg;
        origin.on_hand -= shipment.kg;
        self.shipments.remove(&id);
        Ok(shipment)
    }

    fn stock_mut(&mut self, cargo: Cargo) -> &mut Stock {
        self.stocks.get_mut(&cargo).expect("positive inventory must have a stock balance")
    }

    fn require_available(&self, cargo: Cargo, kg: u64) -> Result<(), InventoryError> {
        if kg == 0 {
            return Err(InventoryError::ZeroMass);
        }
        let available = self.available(cargo);
        if kg > available {
            return Err(InventoryError::InsufficientAvailable { requested: kg, available });
        }
        Ok(())
    }
}
