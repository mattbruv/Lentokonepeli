use serde::Serialize;
use ts_rs::TS;

use crate::{
    entities::{container::PlayerId, player::PlayerGuid, types::Team},
    game_event::{ChatMessage, KillMethod},
    input::PlayerCommand,
    network::encoding::NetworkedBytes,
    output::ServerOutput,
    world::World,
};

use super::file::{ReplayFile, ReplaySummary};

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct ReplayEvent {
    pub tick: u32,
    pub player: PlayerGuid,
    pub event: ReplayEventType,
}

// A subset of ServerOutput with only things we care about for replays
#[derive(Debug, Serialize, TS)]
#[ts(export)]
#[serde(tag = "type", content = "data")]
pub enum ReplayEventType {
    //PlayerJoin(String),
    //PlayerLeave(String),
    //PlayerJoinTeam { id: PlayerId, team: Team },
    ChatMessage(ChatMessage),
    Suicide,
    Killed(PlayerGuid),
    KilledBy(PlayerGuid),

    AbandonedPlane,
    Downed(PlayerGuid),
    DownedBy(PlayerGuid),
    Highlight,
}

#[derive(Serialize, Debug, Clone, TS)]
#[ts(export)]
pub struct ReplayKillEvent {
    pub killer: PlayerGuid,
    pub victim: Option<PlayerGuid>,
    pub method: KillMethod,
}

pub(crate) fn output_to_events(world: &World, tick: u32, event: ServerOutput) -> Vec<ReplayEvent> {
    let mut output: Vec<ReplayEvent> = vec![];

    match event {
        ServerOutput::KillEvent(kill_event) => {
            // Mapping this to a different type with guids is easier
            // than refactoring the entire engine to support guids in KillEvent
            // trust me...
            let killer = world
                .players
                .get(kill_event.killer)
                .unwrap()
                .get_guid()
                .clone();
            let victim = kill_event
                .victim
                .and_then(|x| world.players.get(x))
                .and_then(|x| Some(x.get_guid().clone()));

            match kill_event.method {
                KillMethod::Plane => match victim {
                    Some(v) => {
                        output.push(ReplayEvent {
                            tick,
                            player: killer.clone(),
                            event: ReplayEventType::Downed(v.clone()),
                        });
                        output.push(ReplayEvent {
                            tick,
                            player: v,
                            event: ReplayEventType::DownedBy(killer),
                        });
                    }
                    None => output.push(ReplayEvent {
                        tick,
                        player: killer,
                        event: ReplayEventType::AbandonedPlane,
                    }),
                },
                KillMethod::Man => match victim {
                    Some(v) => {
                        output.push(ReplayEvent {
                            tick,
                            player: killer.clone(),
                            event: ReplayEventType::Killed(v.clone()),
                        });
                        output.push(ReplayEvent {
                            tick,
                            player: v,
                            event: ReplayEventType::KilledBy(killer),
                        });
                    }
                    None => output.push(ReplayEvent {
                        tick,
                        player: killer,
                        event: ReplayEventType::Suicide,
                    }),
                },
            };
        }
        ServerOutput::ChatMessage(guid, chat_message) => output.push(ReplayEvent {
            tick,
            player: guid,
            event: ReplayEventType::ChatMessage(chat_message),
        }),
        _ => {}
    };

    output
}

pub fn get_replay_summary(bytes: Vec<u8>) -> String {
    match ReplayFile::from_bytes(&bytes) {
        Some((_, replay_file)) => {
            let events = summarize_replay(replay_file);
            serde_json::to_string::<ReplaySummary>(&events).unwrap()
        }
        None => "".to_string(),
    }
}

fn summarize_replay(replay_file: ReplayFile) -> ReplaySummary {
    let mut world = World::new();
    world.load_level(&replay_file.level_data);
    world.set_round_settings(
        replay_file.game_time_minutes,
        replay_file.intermission_seconds,
    );
    world.set_game_mode(replay_file.game_mode);
    world.set_rules(replay_file.rules);

    // simulates the entire game and returns all events
    let mut events = world.simulate_until(&replay_file, None, true);
    events.extend(highlight_events(&replay_file));
    events.sort_by_key(|e| e.tick);

    ReplaySummary {
        build_version: replay_file.build_version.clone(),
        build_commit: replay_file.build_commit.clone(),
        level_name: replay_file.level_name.clone(),
        start_time_ms: replay_file.start_time_ms,
        rules: replay_file.rules,
        total_ticks: replay_file.ticks.iter().map(|x| *x.0).max().unwrap(),
        players: replay_file
            .player_guids
            .iter()
            .by_ref()
            .map(|(guid, hashmap_number)| {
                let name = replay_file
                    .ticks
                    .iter()
                    .flat_map(|x| x.1)
                    .find_map(|x| match &x.command {
                        PlayerCommand::AddPlayer(data) | PlayerCommand::AddBot(data)
                            if x.player_guid_index == *hashmap_number =>
                        {
                            Some(data.name.clone())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| "?".to_string());

                (guid.clone(), name)
            })
            .collect(),
        events: events,
    }
}

fn highlight_events(replay_file: &ReplayFile) -> Vec<ReplayEvent> {
    replay_file
        .ticks
        .iter()
        .flat_map(|(tick, commands)| {
            commands
                .iter()
                .filter(|c| matches!(c.command, PlayerCommand::Highlight))
                .filter_map(|c| {
                    replay_file
                        .player_guids
                        .iter()
                        .find(|(_, index)| **index == c.player_guid_index)
                        .map(|(guid, _)| ReplayEvent {
                            tick: *tick,
                            player: guid.clone(),
                            event: ReplayEventType::Highlight,
                        })
                })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input::{AddPlayerData, ServerInput},
        world::HIGHLIGHT_COOLDOWN_TICKS,
    };

    const LEVEL: &str = r#"classic
layer1=...H.....H.....H.....H.....H.....H.....H.....H...
layer2=...R.........................................l...
layer3=........R...............................l........
layer4=...F....T...............................t....f...
layer5=\<#############################################>/
designer=polofel"#;

    fn input(guid: &str, command: PlayerCommand) -> ServerInput {
        ServerInput {
            player_guid: PlayerGuid::from(guid),
            command,
        }
    }

    fn add(guid: &str) -> ServerInput {
        input(
            guid,
            PlayerCommand::AddPlayer(AddPlayerData {
                guid: PlayerGuid::from(guid),
                name: guid.to_string(),
                clan: None,
            }),
        )
    }

    #[test]
    fn highlights_respect_cooldown_and_appear_in_summary() {
        let mut world = World::new();
        world.load_level(LEVEL);
        world.tick(vec![add("a"), add("b")]);

        let mut highlight_ticks = vec![];
        let total = HIGHLIGHT_COOLDOWN_TICKS * 2 + 50;
        for _ in 0..total {
            let next = world.get_tick() + 1;
            world.tick(vec![
                input("a", PlayerCommand::Highlight),
                input("ghost", PlayerCommand::Highlight),
            ]);
            if (next - 2) % HIGHLIGHT_COOLDOWN_TICKS == 0 {
                highlight_ticks.push(next);
            }
        }
        world.tick(vec![input("b", PlayerCommand::Highlight)]);
        let b_tick = world.get_tick();

        let liked: Vec<String> = world
            .flush_changed_state()
            .into_iter()
            .filter_map(|o| match o {
                ServerOutput::Highlight(name) => Some(name),
                _ => None,
            })
            .collect();
        assert_eq!(liked.len(), highlight_ticks.len() + 1);
        assert!(liked.iter().all(|n| n == "a" || n == "b"));

        let summary: serde_json::Value =
            serde_json::from_str(&get_replay_summary(world.get_replay_file_bytes())).unwrap();
        let highlights: Vec<(u64, String)> = summary["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["event"]["type"] == "Highlight")
            .map(|e| {
                (
                    e["tick"].as_u64().unwrap(),
                    e["player"].as_str().unwrap().to_string(),
                )
            })
            .collect();

        let mut expected: Vec<(u64, String)> = highlight_ticks
            .iter()
            .map(|t| (*t as u64, "a".to_string()))
            .collect();
        expected.push((b_tick as u64, "b".to_string()));
        assert_eq!(highlights, expected);
    }

    #[test]
    fn highlight_command_round_trips() {
        let bytes = PlayerCommand::Highlight.to_bytes();
        let (rest, command) = PlayerCommand::from_bytes(&bytes).unwrap();
        assert!(rest.is_empty());
        assert!(matches!(command, PlayerCommand::Highlight));
    }
}
