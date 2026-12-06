use std::collections::{BTreeMap, HashMap};

use crate::{
    entities::{
        background_item::BackgroundItemProperties,
        bomb::BombProperties,
        bullet::BulletProperties,
        bunker::BunkerProperties,
        coast::CoastProperties,
        container::RunwayId,
        explosion::ExplosionProperties,
        ground::GroundProperties,
        hill::HillProperties,
        man::ManProperties,
        plane::{PlaneProperties, PlaneType},
        player::PlayerProperties,
        runway::RunwayProperties,
        types::{EntityType, Team},
        water::WaterProperties,
        world_info::WorldInfoProperties,
    },
    input::{AddPlayerData, PlayerCommand, PlayerKeyboard, RunwaySelection, TeamSelection},
    network::EntityChangeType,
    world::World,
};

use super::{EntityChange, EntityProperties, NetworkedEntity};

pub(crate) fn write_varint(mut value: u32, out: &mut Vec<u8>) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

pub(crate) fn read_varint(bytes: &[u8]) -> Option<(&[u8], u32)> {
    let mut value: u32 = 0;
    for (i, &byte) in bytes.iter().enumerate().take(5) {
        let bits = (byte & 0x7f) as u32;
        if i == 4 && bits > 0x0f {
            return None;
        }
        value |= bits << (7 * i);
        if byte & 0x80 == 0 {
            return Some((&bytes[i + 1..], value));
        }
    }
    None
}

pub type DeltaBase = [i16; 2];

pub trait DeltaProperties: Sized {
    const DELTA_FIELDS: usize;
    fn encode_with(&self, base: &mut DeltaBase) -> Vec<u8>;
    fn decode_with<'a>(bytes: &'a [u8], base: &mut DeltaBase) -> Option<(&'a [u8], Self)>;
}

pub fn write_delta(value: i16, base: &mut i16, out: &mut Vec<u8>) {
    let delta = value as i32 - *base as i32;
    write_varint(((delta << 1) ^ (delta >> 31)) as u32, out);
    *base = value;
}

pub fn read_delta<'a>(bytes: &'a [u8], base: &mut i16) -> Option<(&'a [u8], i16)> {
    let (rest, zigzag) = read_varint(bytes)?;
    let delta = (zigzag >> 1) as i32 ^ -((zigzag & 1) as i32);
    let value = i16::try_from(*base as i32 + delta).ok()?;
    *base = value;
    Some((rest, value))
}

pub fn property_header_bytes(is_property_set_vector: Vec<bool>) -> Vec<u8> {
    let mut groups: Vec<u8> = is_property_set_vector
        .chunks(7)
        .map(|chunk| {
            chunk
                .iter()
                .enumerate()
                .fold(0u8, |byte, (i, &property_is_set)| {
                    if property_is_set {
                        byte | (1 << i)
                    } else {
                        byte
                    }
                })
        })
        .collect();

    while groups.len() > 1 && *groups.last().unwrap() == 0 {
        groups.pop();
    }
    if groups.is_empty() {
        groups.push(0);
    }
    let last = groups.len() - 1;
    for group in &mut groups[..last] {
        *group |= 0x80;
    }
    groups
}

pub fn parse_property_header_bytes(
    header_bytes: &[u8],
    max_groups: usize,
) -> Option<(Vec<bool>, &[u8])> {
    let mut properties = vec![false; max_groups * 7];
    let mut remaining_bytes = header_bytes;

    for group in 0..max_groups {
        let (&byte, rest) = remaining_bytes.split_first()?;
        remaining_bytes = rest;
        for i in 0..7 {
            properties[group * 7 + i] = byte & (1 << i) != 0;
        }
        if byte & 0x80 == 0 {
            return Some((properties, remaining_bytes));
        }
    }

    None
}

pub trait NetworkedBytes {
    fn to_bytes(&self) -> Vec<u8>;
    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)>
    where
        Self: Sized;
}

#[derive(Default)]
pub struct DeltaState {
    bases: HashMap<(u8, u16), DeltaBase>,
}

impl DeltaState {
    pub fn clear(&mut self) {
        self.bases.clear();
    }
}

fn encode_props<P: DeltaProperties>(props: &P, key: (u8, u16), state: &mut DeltaState) -> Vec<u8> {
    if P::DELTA_FIELDS == 0 {
        return props.encode_with(&mut DeltaBase::default());
    }
    props.encode_with(state.bases.entry(key).or_default())
}

fn decode_props<'a, P: DeltaProperties>(
    bytes: &'a [u8],
    key: (u8, u16),
    state: &mut DeltaState,
) -> Option<(&'a [u8], P)> {
    if P::DELTA_FIELDS == 0 {
        return P::decode_with(bytes, &mut DeltaBase::default());
    }
    let mut base = state.bases.get(&key).copied().unwrap_or_default();
    let decoded = P::decode_with(bytes, &mut base)?;
    state.bases.insert(key, base);
    Some(decoded)
}

macro_rules! for_each_entity_type {
    ($apply:ident) => {
        $apply!(
            Man => Man, ManProperties;
            Plane => Plane, PlaneProperties;
            Player => Player, PlayerProperties;
            BackgroundItem => BackgroundItem, BackgroundItemProperties;
            Ground => Ground, GroundProperties;
            Coast => Coast, CoastProperties;
            Runway => Runway, RunwayProperties;
            Water => Water, WaterProperties;
            Bunker => Bunker, BunkerProperties;
            WorldInfo => WorldInfo, WorldInfoProperties;
            Bomb => Bomb, BombProperties;
            Explosion => Explosion, ExplosionProperties;
            Hill => Hill, HillProperties;
            Bullet => Bullet, BulletProperties
        )
    };
}

impl EntityChange {
    pub(crate) fn encode_with(
        &self,
        state: &mut DeltaState,
        prev_type: &mut Option<u8>,
    ) -> Vec<u8> {
        let ent_type_u8 = *self.ent_type.to_bytes().first().unwrap();
        let key = (ent_type_u8, self.id);
        let type_changed = *prev_type != Some(ent_type_u8);
        *prev_type = Some(ent_type_u8);

        let update_type: u32 = match self.update {
            EntityChangeType::Deleted => 0,
            EntityChangeType::Properties(_) => 1,
        };
        let header: u32 = ((self.id as u32) << 2) | ((type_changed as u32) << 1) | update_type;

        let mut encoded = vec![];
        write_varint(header, &mut encoded);
        if type_changed {
            encoded.push(ent_type_u8);
        }

        macro_rules! encode_match {
            ($($variant:ident => $_t:ident, $_p:ident);*) => {
                match &self.update {
                    EntityChangeType::Deleted => {
                        state.bases.remove(&key);
                    }
                    EntityChangeType::Properties(props) => match props {
                        $(EntityProperties::$variant(p) => encoded.extend(encode_props(p, key, state)),)*
                    },
                }
            };
        }
        for_each_entity_type!(encode_match);

        encoded
    }

    pub(crate) fn decode_with<'a>(
        bytes: &'a [u8],
        state: &mut DeltaState,
        prev_type: &mut Option<u8>,
    ) -> Option<(&'a [u8], Self)> {
        let (mut bytes, header) = read_varint(bytes)?;

        let update_type = header & 1;
        let type_changed = header & 2 != 0;
        let entity_id: u16 = (header >> 2).try_into().ok()?;

        let ent_byte = if type_changed {
            let (&byte, rest) = bytes.split_first()?;
            bytes = rest;
            byte
        } else {
            (*prev_type)?
        };
        *prev_type = Some(ent_byte);
        let (_, ent_type) = EntityType::from_bytes(&[ent_byte])?;
        let key = (ent_byte, entity_id);

        macro_rules! decode_match {
            ($($variant:ident => $t:ident, $p:ident);*) => {
                match ent_type {
                    $(EntityType::$t => {
                        let (rest, props) = decode_props::<$p>(bytes, key, state)?;
                        bytes = rest;
                        EntityChangeType::Properties(EntityProperties::$variant(props))
                    })*
                }
            };
        }

        let update = match update_type {
            0 => {
                state.bases.remove(&key);
                EntityChangeType::Deleted
            }
            _ => for_each_entity_type!(decode_match),
        };

        Some((
            bytes,
            EntityChange {
                ent_type,
                id: entity_id,
                update,
            },
        ))
    }
}

impl NetworkedBytes for EntityChange {
    fn to_bytes(&self) -> Vec<u8> {
        self.encode_with(&mut DeltaState::default(), &mut None)
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        Self::decode_with(bytes, &mut DeltaState::default(), &mut None)
    }
}

impl<T: NetworkedBytes> NetworkedBytes for Option<T> {
    fn to_bytes(&self) -> Vec<u8> {
        match self {
            Some(thing) => {
                let mut bytes = vec![1];
                bytes.extend(thing.to_bytes());
                bytes
            }
            None => vec![0],
        }
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let (bytes, is_some) = u8::from_bytes(bytes)?;

        match is_some {
            1 => {
                let (bytes, thing) = T::from_bytes(bytes)?;
                Some((bytes, Some(thing)))
            }
            _ => Some((bytes, None)),
        }
    }
}

impl<T: NetworkedBytes> NetworkedBytes for Vec<T> {
    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes: Vec<u8> = vec![];

        let length: u16 = self.len() as u16;
        bytes.extend(length.to_bytes());
        for entry in self.iter() {
            bytes.extend(entry.to_bytes());
        }

        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)>
    where
        Self: Sized,
    {
        let (bytes, length) = u16::from_bytes(bytes)?; // Extract the length

        let mut remaining_bytes = bytes;
        let mut vec = Vec::with_capacity(length as usize);

        for _ in 0..length {
            let (new_bytes, entry) = T::from_bytes(remaining_bytes)?;
            remaining_bytes = new_bytes;
            vec.push(entry);
        }

        Some((remaining_bytes, vec))
    }
}

impl NetworkedBytes for String {
    fn to_bytes(&self) -> Vec<u8> {
        let bytes = self.as_bytes();
        let mut len = (bytes.len() as u32).to_bytes();
        len.extend(bytes);

        len
    }
    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let (bytes, len) = u32::from_bytes(bytes)?;
        let slice = bytes.get(0..len as usize)?;
        let string_value = std::str::from_utf8(slice).ok()?;

        Some((
            bytes.get(len as usize..).unwrap_or(&[]),
            string_value.into(),
        ))
    }
}

impl NetworkedBytes for i16 {
    fn to_bytes(&self) -> Vec<u8> {
        i16::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = i16::from_le_bytes(bytes.get(..2)?.try_into().ok()?);
        Some((&bytes[2..], value))
    }
}

impl NetworkedBytes for u16 {
    fn to_bytes(&self) -> Vec<u8> {
        u16::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = u16::from_le_bytes(bytes.get(..2)?.try_into().ok()?);
        Some((&bytes[2..], value))
    }
}

impl NetworkedBytes for u32 {
    fn to_bytes(&self) -> Vec<u8> {
        u32::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
        Some((&bytes[4..], value))
    }
}

impl NetworkedBytes for u64 {
    fn to_bytes(&self) -> Vec<u8> {
        u64::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = u64::from_le_bytes(bytes.get(..8)?.try_into().ok()?);
        Some((&bytes[8..], value))
    }
}

impl NetworkedBytes for i32 {
    fn to_bytes(&self) -> Vec<u8> {
        i32::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
        Some((&bytes[4..], value))
    }
}

impl<K: NetworkedBytes + Ord, V: NetworkedBytes> NetworkedBytes for BTreeMap<K, V> {
    fn to_bytes(&self) -> Vec<u8> {
        let len = self.len() as u32;
        let mut bytes = vec![];

        bytes.extend(len.to_bytes());

        for (key, value) in self.iter() {
            bytes.extend(key.to_bytes());
            bytes.extend(value.to_bytes());
        }

        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)>
    where
        Self: Sized,
    {
        let mut btree_map = BTreeMap::new();

        let (bytes, length) = u32::from_bytes(bytes)?;

        let mut slice = bytes;

        for _ in 0..length {
            let (bytes, guid) = K::from_bytes(slice)?;
            let (bytes, index) = V::from_bytes(bytes)?;
            btree_map.insert(guid, index);
            slice = bytes
        }

        Some((slice, btree_map))
    }
}

impl NetworkedBytes for u8 {
    fn to_bytes(&self) -> Vec<u8> {
        u8::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = u8::from_le_bytes(bytes.get(..1)?.try_into().ok()?);
        Some((&bytes[1..], value))
    }
}

impl NetworkedBytes for bool {
    fn to_bytes(&self) -> Vec<u8> {
        vec![if *self { 1 } else { 0 }]
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = *bytes.first()? != 0;
        Some((&bytes[1..], value))
    }
}

impl NetworkedBytes for i8 {
    fn to_bytes(&self) -> Vec<u8> {
        i8::to_le_bytes(*self).into()
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let value = i8::from_le_bytes(bytes.get(..1)?.try_into().ok()?);
        Some((&bytes[1..], value))
    }
}

impl NetworkedBytes for PlayerCommand {
    /*
           let update: EntityChangeType = match update_type {
           0 => EntityChangeType::Deleted,

           // for each possible type:
           // parse the properties from bytes,
           // advance the byte array,
           // and return the new struct
           1 => match ent_type {
               EntityType::Man => {
                   let (slice, props) = ManProperties::from_bytes(bytes);
                   bytes = slice;
                   EntityChangeType::Properties(EntityProperties::Man(props))
               }
               EntityType::Plane => {
    */
    fn to_bytes(&self) -> Vec<u8> {
        let mut bytes = vec![];

        match self {
            PlayerCommand::PlayerKeyboard(player_keyboard) => {
                bytes.push(0);
                bytes.extend(player_keyboard.to_bytes());
            }
            PlayerCommand::RemovePlayer => {
                bytes.push(1);
            }
            PlayerCommand::PlayerChooseTeam(team_selection) => {
                bytes.push(2);
                bytes.extend(team_selection.team.to_bytes());
            }
            PlayerCommand::PlayerChooseRunway(runway_selection) => {
                bytes.push(3);
                bytes.extend(runway_selection.runway_id.to_bytes());
                bytes.extend(runway_selection.plane_type.to_bytes());
            }
            PlayerCommand::AddPlayer(data) => {
                bytes.push(4);
                bytes.extend(data.to_bytes());
            }
            PlayerCommand::SendMessage(msg, is_global) => {
                bytes.push(5);
                bytes.extend(msg.to_bytes());
                bytes.extend(is_global.to_bytes());
            }
            PlayerCommand::SetPing(ping) => {
                bytes.push(6);
                bytes.extend(ping.to_bytes());
            }
            PlayerCommand::AddBot(data) => {
                bytes.push(7);
                bytes.extend(data.to_bytes());
            }
            PlayerCommand::EndRound => {
                bytes.push(8);
            }
            PlayerCommand::Highlight => {
                bytes.push(9);
            }
        };

        bytes
    }

    fn from_bytes(bytes: &[u8]) -> Option<(&[u8], Self)> {
        let (mut bytes, command_type) = u8::from_bytes(bytes)?;

        let command = match command_type {
            0 => {
                let (slice, keyboard) = PlayerKeyboard::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::PlayerKeyboard(keyboard)
            }
            1 => PlayerCommand::RemovePlayer,
            2 => {
                let (slice, team) = Option::<Team>::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::PlayerChooseTeam(TeamSelection { team })
            }
            3 => {
                let (slice, runway_id) = RunwayId::from_bytes(bytes)?;
                bytes = slice;
                let (slice, plane_type) = PlaneType::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::PlayerChooseRunway(RunwaySelection {
                    runway_id,
                    plane_type,
                })
            }
            4 => {
                let (slice, player_data) = AddPlayerData::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::AddPlayer(player_data)
            }
            5 => {
                let (slice, msg) = String::from_bytes(bytes)?;
                let (slice, is_global) = bool::from_bytes(slice)?;
                bytes = slice;
                PlayerCommand::SendMessage(msg, is_global)
            }
            6 => {
                let (slice, ping) = u16::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::SetPing(ping)
            }
            7 => {
                let (slice, player_data) = AddPlayerData::from_bytes(bytes)?;
                bytes = slice;
                PlayerCommand::AddBot(player_data)
            }
            8 => PlayerCommand::EndRound,
            9 => PlayerCommand::Highlight,
            _ => return None,
        };

        Some((bytes, command))
    }
}

impl World {
    pub fn get_full_state(&self) -> Vec<EntityChange> {
        let mut state = vec![];
        state.push(self.world_info.get_all_full_state());
        // player state should be serialized first
        state.extend(self.planes.get_all_full_state());
        state.extend(self.men.get_all_full_state());
        state.extend(self.background_items.get_all_full_state());
        state.extend(self.grounds.get_all_full_state());
        state.extend(self.coasts.get_all_full_state());
        state.extend(self.runways.get_all_full_state());
        state.extend(self.waters.get_all_full_state());
        state.extend(self.bunkers.get_all_full_state());
        state.extend(self.bombs.get_all_full_state());
        state.extend(self.explosions.get_all_full_state());
        state.extend(self.hills.get_all_full_state());
        state.extend(self.bullets.get_all_full_state());
        state.extend(self.players.get_all_full_state());
        state
    }

    pub(crate) fn get_changed_state(&mut self) -> Vec<EntityChange> {
        let mut state = vec![];

        if self.world_info.has_changes() {
            state.push(self.world_info.get_all_changed_state());
        }

        // player state should be serialized first
        state.extend(self.planes.get_all_changed_state());
        state.extend(self.men.get_all_changed_state());
        state.extend(self.background_items.get_all_changed_state());
        state.extend(self.grounds.get_all_changed_state());
        state.extend(self.coasts.get_all_changed_state());
        state.extend(self.runways.get_all_changed_state());
        state.extend(self.waters.get_all_changed_state());
        state.extend(self.bunkers.get_all_changed_state());
        state.extend(self.bombs.get_all_changed_state());
        state.extend(self.explosions.get_all_changed_state());
        state.extend(self.hills.get_all_changed_state());
        state.extend(self.bullets.get_all_changed_state());
        state.extend(self.players.get_all_changed_state());
        state
    }
}
