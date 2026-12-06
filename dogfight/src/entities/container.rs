use std::collections::BTreeMap;

use crate::network::{EntityChange, EntityChangeType, NetworkedEntity};

use super::player::ControllingEntity;
use super::player::Player;
use crate::entities::types::EntityType;
use crate::network::encoding::NetworkedBytes;
use serde::Deserialize;
use serde::Serialize;
use ts_rs::TS;

pub type EntityIdWrappedType = u16;

pub const MAX_ENTITIES_PER_TYPE: u16 = 2048;

macro_rules! impl_from_u16 {
    ($($id_type:ident),*) => {
        $(
            #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, TS, Deserialize)]
            #[ts(export)]
            pub struct $id_type(EntityIdWrappedType);

            impl From<EntityIdWrappedType> for $id_type {
                fn from(id: EntityIdWrappedType) -> Self {
                    $id_type(id)
                }
            }

            impl EntityId for $id_type {
                fn raw_value(self) -> u16 {
                    self.0
                }
            }

            impl NetworkedBytes for $id_type {
                fn to_bytes(&self) -> Vec<u8> {
                    let mut bytes: Vec<u8> = vec![];
                    // Extract u16 value to bytes
                    bytes.extend(self.0.to_bytes());
                    bytes
                }

                fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
                    let (bytes, val) = u16::from_bytes(bytes)?;
                    Some((bytes, Self(val)))
                }
            }
        )*
    };
}

pub trait EntityId {
    fn raw_value(self) -> u16;
}

// Use the macro for multiple ID types
impl_from_u16!(
    PlayerId,
    PlaneId, //
    BackgroundItemId,
    ManId,
    GroundId,
    CoastId,
    RunwayId,
    WaterId,
    BunkerId,
    BombId,
    ExplosionId,
    HillId,
    BulletId
);

#[derive(Clone)]
pub struct EntityContainer<T, EntId>
where
    T: NetworkedEntity,
    EntId: From<u16> + Copy + Ord,
{
    ent_type: EntityType,
    ids: Vec<EntId>,
    next_fresh_id: u16,
    freed_ids: Vec<EntId>,
    removed_ids: Vec<EntId>,
    map: BTreeMap<EntId, T>,
}

impl<T, EntId> EntityContainer<T, EntId>
where
    T: NetworkedEntity,
    EntId: From<u16> + Copy + Ord + EntityId,
{
    pub fn new(ent_type: EntityType) -> EntityContainer<T, EntId> {
        let container: EntityContainer<T, EntId> = EntityContainer {
            ent_type: ent_type,
            ids: vec![],
            next_fresh_id: 0,
            freed_ids: vec![],
            removed_ids: vec![],
            map: BTreeMap::new(),
        };

        container
    }

    /**
     * Try to insert an entity into the HashMap.
     * returns the entity if it was successfully inserted,
     * otherwise returns None
     */
    pub fn insert(&mut self, entity: T) -> Option<(EntId, &T)> {
        // Try to get an available ID
        if let Some(id) = self.take_id() {
            // If an entity already exists, cancel this operation
            if let Some(_) = self.get(id) {
                self.ids.push(id);
                return None;
            }

            // This is a little weird.
            // Inserting into a hashmap returns None if nothing was there,
            // not Some(inserted_item) like I originally assumed.
            // It was backwards.
            self.map.insert(id, entity);
            return Some((id, self.get(id).unwrap()));
        }
        None
    }

    fn take_id(&mut self) -> Option<EntId> {
        if let Some(id) = self.ids.pop() {
            return Some(id);
        }
        if self.next_fresh_id < MAX_ENTITIES_PER_TYPE {
            let id = EntId::from(self.next_fresh_id);
            self.next_fresh_id += 1;
            return Some(id);
        }
        None
    }

    pub fn remove(&mut self, id: EntId) -> Option<T> {
        let ent = self.map.remove(&id);

        if let Some(_) = ent {
            self.freed_ids.push(id);
            self.removed_ids.push(id);
        }

        ent
    }

    pub fn recycle_freed_ids(&mut self) {
        self.ids.append(&mut self.freed_ids);
    }

    pub fn recycle_freed_ids_except(&mut self, held: impl Fn(&EntId) -> bool) {
        let (kept, mut recycled): (Vec<EntId>, Vec<EntId>) =
            self.freed_ids.drain(..).partition(|id| held(id));
        self.ids.append(&mut recycled);
        self.freed_ids = kept;
    }

    pub fn get_mut(&mut self, id: EntId) -> Option<&mut T> {
        self.map.get_mut(&id)
    }

    pub fn get(&self, id: EntId) -> Option<&T> {
        self.map.get(&id)
    }

    pub fn get_map_mut(&mut self) -> &mut BTreeMap<EntId, T> {
        &mut self.map
    }

    pub fn get_map(&self) -> &BTreeMap<EntId, T> {
        &self.map
    }

    pub fn get_all_full_state(&self) -> Vec<EntityChange> {
        self.map
            .iter()
            .map(|(id, ent)| EntityChange {
                ent_type: self.ent_type,
                id: id.raw_value(),
                update: EntityChangeType::Properties(ent.get_full_properties()),
            })
            .collect()
    }

    pub fn get_all_changed_state(&mut self) -> Vec<EntityChange> {
        let mut changes: Vec<EntityChange> = self
            .removed_ids
            .drain(..)
            .map(|id| EntityChange {
                ent_type: self.ent_type,
                id: id.raw_value(),
                update: EntityChangeType::Deleted,
            })
            .collect();

        changes.extend(
            self.map
                .iter_mut()
                .filter(|(_, ent)| ent.has_changes())
                .map(|(id, ent)| EntityChange {
                    ent_type: self.ent_type,
                    id: id.raw_value(),
                    update: EntityChangeType::Properties(ent.get_changed_properties_and_reset()),
                }),
        );

        changes
    }
}

impl EntityContainer<Player, PlayerId> {
    pub fn get_player_controlling(
        &mut self,
        ent: ControllingEntity,
    ) -> Option<(&PlayerId, &mut Player)> {
        self.get_map_mut()
            .iter_mut()
            .find(|(_, p)| match p.get_controlling() {
                Some(controlled) => controlled == ent,
                None => false,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{hill::Hill, types::Terrain};

    struct PrefilledIds {
        ids: Vec<u16>,
        freed: Vec<u16>,
        live: std::collections::BTreeSet<u16>,
    }

    impl PrefilledIds {
        fn insert(&mut self) -> Option<u16> {
            let id = self.ids.pop()?;
            self.live.insert(id);
            Some(id)
        }
        fn remove(&mut self, id: u16) {
            if self.live.remove(&id) {
                self.freed.push(id);
            }
        }
        fn recycle(&mut self) {
            self.ids.append(&mut self.freed);
        }
    }

    #[test]
    fn ids_are_handed_out_in_the_same_order_as_a_prefilled_stack() {
        let mut container: EntityContainer<Hill, HillId> = EntityContainer::new(EntityType::Hill);
        let mut reference = PrefilledIds {
            ids: (0..MAX_ENTITIES_PER_TYPE).rev().collect(),
            freed: vec![],
            live: Default::default(),
        };
        let mut seed: u32 = 12345;
        let mut next = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            seed >> 16
        };

        for _ in 0..20_000 {
            match next() % 10 {
                0..=4 => {
                    let got = container
                        .insert(Hill::new(Terrain::Normal, 0, 0))
                        .map(|(id, _)| id.raw_value());
                    assert_eq!(got, reference.insert());
                }
                5..=7 => {
                    let live: Vec<u16> = reference.live.iter().copied().collect();
                    if !live.is_empty() {
                        let id = live[next() as usize % live.len()];
                        container.remove(HillId::from(id));
                        reference.remove(id);
                    }
                }
                _ => {
                    container.recycle_freed_ids();
                    reference.recycle();
                }
            }
        }
        assert!(reference.live.len() > 100);
    }

    #[test]
    fn ids_run_out_at_the_per_type_limit() {
        let mut container: EntityContainer<Hill, HillId> = EntityContainer::new(EntityType::Hill);
        for expected in 0..MAX_ENTITIES_PER_TYPE {
            let (id, _) = container.insert(Hill::new(Terrain::Normal, 0, 0)).unwrap();
            assert_eq!(id.raw_value(), expected);
        }
        assert!(container.insert(Hill::new(Terrain::Normal, 0, 0)).is_none());
        container.remove(HillId::from(7));
        container.recycle_freed_ids();
        assert_eq!(
            container
                .insert(Hill::new(Terrain::Normal, 0, 0))
                .unwrap()
                .0
                .raw_value(),
            7
        );
    }
}
