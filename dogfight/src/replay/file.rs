use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::{
    debug::log,
    entities::{player::PlayerGuid, world_info::GameMode},
    input::{PlayerCommand, ServerInput},
    network::encoding::NetworkedBytes,
    rules::GameRules,
    world::World,
};

use super::events::{output_to_events, ReplayEvent};

#[derive(Serialize, Deserialize, Debug, Clone, TS)]
#[ts(export)]
pub struct ReplayTickCommand {
    pub player_guid_index: u16,
    pub command: PlayerCommand,
}

impl ReplayTickCommand {
    pub fn new(player_guid_index: u16, command: PlayerCommand) -> Self {
        Self {
            player_guid_index,
            command,
        }
    }
}

#[derive(Serialize, Deserialize, Debug)]
pub struct ReplayTick {
    pub tick_number: u32,
    pub commands: Vec<ReplayTickCommand>,
}

impl ReplayTick {
    pub fn new(tick_number: u32, commands: Vec<ReplayTickCommand>) -> Self {
        return Self {
            tick_number,
            commands,
        };
    }
}

#[derive(Serialize, Deserialize, Debug, TS, Clone)]
#[ts(export)]
pub struct ReplayFile {
    pub build_version: String,
    pub build_commit: String,

    pub level_name: String,
    pub level_data: String,

    pub game_time_minutes: u16,
    pub intermission_seconds: u16,
    pub game_mode: GameMode,

    #[ts(type = "number | null")]
    pub start_time_ms: Option<u64>,

    pub rules: GameRules,

    pub player_guids: BTreeMap<PlayerGuid, u16>,

    pub ticks: BTreeMap<u32, Vec<ReplayTickCommand>>,
}

#[derive(Serialize, Debug, TS)]
#[ts(export)]
pub struct ReplaySummary {
    pub build_version: String,
    pub build_commit: String,
    pub level_name: String,
    #[ts(type = "number | null")]
    pub start_time_ms: Option<u64>,
    pub rules: GameRules,
    pub total_ticks: u32,
    pub players: BTreeMap<PlayerGuid, String>,
    pub events: Vec<ReplayEvent>,
}

#[derive(Serialize, Debug, TS)]
#[ts(export)]
pub struct ReplayVersion {
    pub build_version: String,
    pub build_commit: String,
}

pub fn get_replay_version(bytes: Vec<u8>) -> String {
    match ReplayFile::from_bytes(&bytes) {
        Some((_, replay_file)) => serde_json::to_string(&ReplayVersion {
            build_version: replay_file.build_version,
            build_commit: replay_file.build_commit,
        })
        .unwrap(),
        None => "".to_string(),
    }
}

pub fn get_build_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

pub fn get_commit_version() -> &'static str {
    env!("COMMIT")
}

impl ReplayFile {
    pub fn new() -> Self {
        ReplayFile {
            build_version: get_build_version(),
            build_commit: get_commit_version().to_string(),
            level_data: "".to_string(),
            level_name: "".to_string(),
            game_time_minutes: 0,
            intermission_seconds: 20,
            game_mode: GameMode::Normal,
            start_time_ms: None,
            rules: GameRules::default(),
            player_guids: BTreeMap::new(),
            ticks: BTreeMap::new(),
        }
    }
}

impl World {
    pub(crate) fn add_replay_input(&mut self, tick_number: u32, input: &Vec<ServerInput>) -> () {
        if input.len() <= 0 {
            return;
        }

        let mut commands = vec![];

        for entry in input {
            let guid = &entry.player_guid;
            let next_index = self.replay_file.player_guids.len() as u16;

            let index = match self.replay_file.player_guids.get(guid) {
                Some(existing_id) => *existing_id,
                None => match self
                    .replay_file
                    .player_guids
                    .insert(guid.clone(), next_index)
                {
                    Some(_) => panic!("Item already existed!"),
                    None => next_index,
                },
            };

            commands.push(ReplayTickCommand::new(index, entry.command.clone()));
        }

        self.replay_file.ticks.insert(tick_number, commands);

        // log(format!("entries: {}", self.replay_file.ticks.len()));
    }

    pub fn get_replay_file_bytes(&self) -> Vec<u8> {
        self.replay_file.to_bytes()
    }

    pub fn simulate_until(
        &mut self,
        replay: &ReplayFile,
        tick: Option<u32>,
        flush_changed_state: bool,
    ) -> Vec<ReplayEvent> {
        let mut events = vec![];

        let start_tick = self.get_tick();
        let max_tick = match tick {
            Some(end) => end,
            None => replay.ticks.iter().map(|t| *t.0).max().unwrap(),
        };

        // ~8-9 seconds to parse 60 minute replay without optimization

        for current_tick in start_tick..max_tick {
            let maybe_input = replay.ticks.get(&(current_tick + 1));
            let input: Vec<ServerInput> = match maybe_input {
                Some(tick_data) => tick_data
                    .iter()
                    .map(|c| {
                        let player_guid = replay
                            .player_guids
                            .iter()
                            .find(|x| *x.1 == c.player_guid_index)
                            // Since the hashmap saves with ordered keys, we cannot use nth
                            // but rather have to find the guid where the values are the same
                            // this took forever to figure out.
                            //.nth(c.player_guid_index as usize)
                            .unwrap()
                            .0
                            .clone();

                        if let PlayerCommand::AddPlayer(p) = &c.command {
                            log(format!("guid ADD replay input: {:?}", c));
                        }

                        ServerInput {
                            player_guid,
                            command: c.command.clone(),
                        }
                    })
                    .collect(),
                None => vec![],
            };

            self.tick(input);

            if flush_changed_state {
                let output = self.flush_changed_state();
                let tick_events: Vec<ReplayEvent> = output
                    .iter()
                    .flat_map(|x| output_to_events(self, current_tick + 1, x.clone()))
                    .collect();

                events.extend(tick_events);
            }
        }

        events
    }
}
