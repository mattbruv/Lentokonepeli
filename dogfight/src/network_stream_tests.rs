use std::collections::BTreeMap;

use serde_json::Value;

use crate::{
    bots::{AddBotRequest, BotDifficulty, BotManager},
    entities::{player::PlayerGuid, types::Team, world_info::GameMode},
    input::ServerInput,
    network::{
        encoding::{
            parse_property_header_bytes, property_header_bytes, read_delta, write_delta,
            DeltaState, NetworkedBytes,
        },
        game_events_from_stream, game_events_to_stream, EntityChangeType,
    },
    output::ServerOutput,
    rules::GameRules,
    world::World,
};

const CLASSIC: &str = r#"classic
layer1=...H.....H.....H.....H.....H.....H.....H.....H...
layer2=...R.........................................l...
layer3=........R...............................l........
layer4=...F....T...............................t....f...
layer5=\<#############################################>/
designer=polofel"#;

type Mirror = BTreeMap<(String, u16), serde_json::Map<String, Value>>;

fn new_world() -> World {
    let mut world = World::new();
    world.load_level(CLASSIC);
    world.set_round_settings(0, 20);
    world.set_game_mode(GameMode::Normal);
    world
}

fn new_bots(count: usize) -> BotManager {
    let mut bots = BotManager::new();
    for i in 0..count {
        let team = if i % 2 == 0 {
            Team::Centrals
        } else {
            Team::Allies
        };
        bots.add_bot(AddBotRequest {
            guid: PlayerGuid::from(format!("bot{i}").as_str()),
            name: format!("bot{i}"),
            team: Some(team),
            difficulty: BotDifficulty::Hard,
        });
    }
    bots
}

fn apply(mirror: &mut Mirror, events: &[ServerOutput]) {
    for event in events {
        let ServerOutput::EntityChanges(changes) = event else {
            continue;
        };
        for change in changes {
            let key = (format!("{:?}", change.ent_type), change.id);
            match &change.update {
                EntityChangeType::Deleted => {
                    mirror.remove(&key);
                }
                EntityChangeType::Properties(props) => {
                    let value = serde_json::to_value(props).unwrap();
                    let entry = mirror.entry(key).or_default();
                    for (name, prop) in value["props"].as_object().unwrap() {
                        entry.insert(name.clone(), prop.clone());
                    }
                }
            }
        }
    }
}

fn world_mirror(world: &World) -> Mirror {
    let mut mirror = Mirror::new();
    apply(
        &mut mirror,
        &[ServerOutput::EntityChanges(world.get_full_state())],
    );
    mirror
}

fn json(events: &[ServerOutput]) -> String {
    serde_json::to_string(events).unwrap()
}

struct Guest {
    decoder: DeltaState,
    mirror: Mirror,
}

impl Guest {
    fn receive(&mut self, bytes: &[u8]) -> Vec<ServerOutput> {
        let events = game_events_from_stream(bytes, &mut self.decoder);
        apply(&mut self.mirror, &events);
        events
    }
}

fn new_guest() -> Guest {
    Guest {
        decoder: DeltaState::default(),
        mirror: Mirror::new(),
    }
}

fn simulate_host(
    bot_count: usize,
    ticks: u32,
    interval: u32,
    join_ticks: &[u32],
    restart_tick: Option<u32>,
) {
    let mut world = new_world();
    let mut bots = new_bots(bot_count);
    let mut encoder = DeltaState::default();
    let mut host = new_guest();
    let mut guests: Vec<Guest> = vec![];
    let mut pending = 0;
    let mut pending_input: Vec<ServerInput> = vec![];

    for tick in 1..=ticks {
        if Some(tick) == restart_tick {
            let (restarted, rejoin) =
                world.restarted(CLASSIC, GameMode::Normal, 0, 20, GameRules::default());
            world = restarted;
            bots.reset();
            pending_input = rejoin;
            encoder.clear();
            host.mirror.clear();
            host.decoder.clear();
            for guest in &mut guests {
                guest.mirror.clear();
                guest.decoder.clear();
            }
        }
        pending += join_ticks.iter().filter(|t| **t == tick).count();

        let mut input = std::mem::take(&mut pending_input);
        input.extend(bots.tick(&world));
        world.tick(input);
        if tick % interval != 0 {
            continue;
        }

        let events = world.flush_changed_state();
        let bytes = game_events_to_stream(&events, &mut encoder, false);
        let decoded = host.receive(&bytes);
        assert_eq!(json(&decoded), json(&events), "host decode at tick {tick}");
        for guest in &mut guests {
            let decoded = guest.receive(&bytes);
            assert_eq!(json(&decoded), json(&events), "guest decode at tick {tick}");
        }

        if pending > 0 {
            let full = vec![ServerOutput::EntityChanges(world.get_full_state())];
            let keyframe = game_events_to_stream(&full, &mut encoder, true);
            for _ in 0..pending {
                let mut guest = new_guest();
                guest.receive(&keyframe);
                guests.push(guest);
            }
            pending = 0;
        }

        let expected = world_mirror(&world);
        assert_eq!(host.mirror, expected, "host mirror at tick {tick}");
        for (i, guest) in guests.iter().enumerate() {
            assert_eq!(guest.mirror, expected, "guest {i} mirror at tick {tick}");
        }
    }

    assert_eq!(guests.len(), join_ticks.len());
}

#[test]
fn delta_round_trips_every_value_from_any_base() {
    let samples = [
        i16::MIN,
        i16::MIN + 1,
        -8193,
        -8192,
        -65,
        -64,
        -1,
        0,
        1,
        63,
        64,
        8191,
        8192,
        i16::MAX - 1,
        i16::MAX,
    ];
    for &base in &samples {
        for &value in &samples {
            let mut encode_base = base;
            let mut bytes = vec![];
            write_delta(value, &mut encode_base, &mut bytes);
            assert!(bytes.len() <= 3);
            let mut decode_base = base;
            let (rest, decoded) = read_delta(&bytes, &mut decode_base).unwrap();
            assert!(rest.is_empty());
            assert_eq!(decoded, value);
            assert_eq!(encode_base, value);
            assert_eq!(decode_base, value);
        }
    }
}

#[test]
fn small_deltas_fit_in_one_byte() {
    for delta in -64i16..=63 {
        let mut base = 1000;
        let mut bytes = vec![];
        write_delta(1000 + delta, &mut base, &mut bytes);
        assert_eq!(bytes.len(), 1, "delta {delta}");
    }
}

#[test]
fn property_header_round_trips_and_trims_empty_groups() {
    for len in 1..=21usize {
        let groups = (len + 6) / 7;
        for bit in 0..len {
            let mut set = vec![false; len];
            set[bit] = true;
            let bytes = property_header_bytes(set.clone());
            assert_eq!(bytes.len(), bit / 7 + 1);
            let (parsed, rest) = parse_property_header_bytes(&bytes, groups).unwrap();
            assert!(rest.is_empty());
            assert_eq!(&parsed[..len], &set[..]);
            assert!(parsed[len..].iter().all(|b| !b));
        }
        let bytes = property_header_bytes(vec![false; len]);
        assert_eq!(bytes, vec![0]);
        let all = property_header_bytes(vec![true; len]);
        assert_eq!(all.len(), groups);
        assert_eq!(
            parse_property_header_bytes(&all, groups).unwrap().0[..len],
            vec![true; len][..]
        );
    }
}

#[test]
fn property_header_rejects_truncated_or_overlong_input() {
    assert!(parse_property_header_bytes(&[], 1).is_none());
    assert!(parse_property_header_bytes(&[0x81], 2).is_none());
    assert!(parse_property_header_bytes(&[0x81, 0x81], 2).is_none());
}

#[test]
fn stream_matches_world_every_tick() {
    simulate_host(8, 4_000, 1, &[], None);
}

#[test]
fn stream_matches_world_with_slower_update_rates() {
    for interval in [2, 3, 5] {
        simulate_host(8, 3_000, interval, &[], None);
    }
}

#[test]
fn guests_joining_mid_game_stay_in_sync() {
    simulate_host(8, 4_000, 1, &[1, 250, 1_337, 1_337, 3_001], None);
    simulate_host(8, 4_000, 5, &[3, 777, 2_500], None);
}

#[test]
fn changing_the_game_keeps_everyone_in_sync() {
    simulate_host(8, 4_000, 1, &[100, 2_100], Some(2_000));
    simulate_host(8, 4_000, 3, &[2_000], Some(1_500));
}

#[test]
fn keyframe_after_unflushed_ticks_resyncs_a_single_stream() {
    let mut world = new_world();
    let mut bots = new_bots(8);
    let mut encoder = DeltaState::default();
    let mut viewer = new_guest();

    for _ in 0..500 {
        let input = bots.tick(&world);
        world.tick(input);
        let events = world.flush_changed_state();
        viewer.receive(&game_events_to_stream(&events, &mut encoder, false));
    }

    for _ in 0..300 {
        let input = bots.tick(&world);
        world.tick(input);
    }
    world.flush_changed_state();
    viewer.mirror.clear();
    let full = vec![ServerOutput::EntityChanges(world.get_full_state())];
    viewer.receive(&game_events_to_stream(&full, &mut encoder, true));

    for _ in 0..500 {
        let input = bots.tick(&world);
        world.tick(input);
        let events = world.flush_changed_state();
        let decoded = viewer.receive(&game_events_to_stream(&events, &mut encoder, false));
        assert_eq!(json(&decoded), json(&events));
        assert_eq!(viewer.mirror, world_mirror(&world));
    }
}

#[test]
fn stateless_encoding_round_trips() {
    let mut world = new_world();
    let mut bots = new_bots(8);
    for _ in 0..600 {
        let input = bots.tick(&world);
        world.tick(input);
    }
    let events = vec![ServerOutput::EntityChanges(world.get_full_state())];
    for event in &events {
        let bytes = event.to_bytes();
        let (rest, decoded) = ServerOutput::from_bytes(&bytes).unwrap();
        assert!(rest.is_empty());
        assert_eq!(json(&[decoded]), json(&[event.clone()]));
    }
}

#[test]
fn malformed_stream_is_rejected_without_panicking() {
    let mut state = DeltaState::default();
    assert!(game_events_from_stream(&[], &mut state).is_empty());
    assert!(game_events_from_stream(&[2, 0], &mut state).is_empty());
    assert!(game_events_from_stream(&[0, 1, 99], &mut state).is_empty());
    assert!(game_events_from_stream(&[0, 1, 0, 1, 0b0000_0101], &mut state).is_empty());
    for len in 0..64usize {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 37 + 11) as u8).collect();
        let _ = game_events_from_stream(&bytes, &mut state);
    }
}
