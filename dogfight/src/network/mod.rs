pub mod encoding;
pub mod property;

use serde::Serialize;
use ts_rs::TS;

use crate::{
    entities::{
        background_item::BackgroundItemProperties, bomb::BombProperties, bullet::BulletProperties,
        bunker::BunkerProperties, coast::CoastProperties, container::EntityIdWrappedType,
        explosion::ExplosionProperties, ground::GroundProperties, hill::HillProperties,
        man::ManProperties, plane::PlaneProperties, player::PlayerProperties,
        runway::RunwayProperties, types::EntityType, water::WaterProperties,
        world_info::WorldInfoProperties,
    },
    input::PlayerCommand,
    output::ServerOutput,
    replay::file::{ReplayFile, ReplaySummary, ReplayTick},
};

use self::encoding::{read_varint, write_varint, DeltaState, NetworkedBytes};

pub trait NetworkedEntity {
    fn get_full_properties(&self) -> EntityProperties;
    fn get_changed_properties_and_reset(&mut self) -> EntityProperties;
    fn has_changes(&self) -> bool;
}

/*
pub(crate) fn entity_changes_to_json(state: Vec<EntityChange>) -> String {
    serde_json::to_string(&state).unwrap()
}
*/

pub fn game_events_to_stream(
    events: &[ServerOutput],
    state: &mut DeltaState,
    keyframe: bool,
) -> Vec<u8> {
    if keyframe {
        state.clear();
    }
    let mut bytes = vec![keyframe as u8];
    write_varint(events.len() as u32, &mut bytes);
    for event in events {
        bytes.extend(event.encode_with(state));
    }
    bytes
}

pub fn game_events_from_stream(bytes: &[u8], state: &mut DeltaState) -> Vec<ServerOutput> {
    let Some((&kind, rest)) = bytes.split_first() else {
        return vec![];
    };
    match kind {
        0 => {}
        1 => state.clear(),
        _ => return vec![],
    }
    let Some((mut rest, count)) = read_varint(rest) else {
        return vec![];
    };
    let mut events = vec![];
    for _ in 0..count {
        match ServerOutput::decode_with(rest, state) {
            Some((remaining, event)) => {
                rest = remaining;
                events.push(event);
            }
            None => return vec![],
        }
    }
    events
}

pub fn player_command_json_from_binary(bytes: &Vec<u8>) -> String {
    match PlayerCommand::from_bytes(bytes) {
        Some((_, command)) => serde_json::to_string(&command).unwrap_or("".to_string()),
        None => "".to_string(),
    }
}

pub fn player_command_json_to_binary(command_json: &str) -> Vec<u8> {
    let command = player_command_from_json(command_json);
    command.to_bytes()
}

pub fn replay_file_json_to_binary(replay_file_json: &str) -> Vec<u8> {
    let input = serde_json::from_str::<ReplayFile>(&replay_file_json).unwrap();
    input.to_bytes()
}

pub fn replay_tick_json_to_binary(replay_tick_json: &str) -> Vec<u8> {
    let input = serde_json::from_str::<ReplayTick>(&replay_tick_json).unwrap();
    input.to_bytes()
}
pub fn replay_tick_binary_to_json(replay_tick_binary: Vec<u8>) -> String {
    let value = ReplayTick::from_bytes(&replay_tick_binary);
    match value {
        Some((_, replay_tick)) => serde_json::to_string(&replay_tick).unwrap(),
        None => "".to_string(),
    }
}

fn player_command_from_json(command_json: &str) -> PlayerCommand {
    serde_json::from_str::<PlayerCommand>(&command_json).unwrap()
}

pub fn game_events_to_json(events: &Vec<ServerOutput>) -> String {
    serde_json::to_string(&events).unwrap()
}

#[derive(Serialize, Debug, Clone, TS)]
#[ts(export)]
pub struct EntityChange {
    pub ent_type: EntityType,
    pub id: EntityIdWrappedType,
    pub update: EntityChangeType,
}

#[derive(Serialize, Debug, Clone, TS)]
#[ts(export)]
#[serde(tag = "type", content = "data")]
pub enum EntityChangeType {
    Deleted,
    Properties(EntityProperties),
}

#[derive(Serialize, Debug, Clone, TS)]
#[ts(export)]
#[serde(tag = "type", content = "props")]
pub enum EntityProperties {
    WorldInfo(WorldInfoProperties),
    Man(ManProperties),
    Plane(PlaneProperties),
    Player(PlayerProperties),
    BackgroundItem(BackgroundItemProperties),
    Ground(GroundProperties),
    Coast(CoastProperties),
    Runway(RunwayProperties),
    Water(WaterProperties),
    Bunker(BunkerProperties),
    Bomb(BombProperties),
    Explosion(ExplosionProperties),
    Hill(HillProperties),
    Bullet(BulletProperties),
}
