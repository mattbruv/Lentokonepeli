use std::collections::BTreeMap;

use crate::{
    collision::{BoundingBox, SolidEntity},
    entities::{
        container::RunwayId,
        plane::PlaneType,
        player::{ControllingEntity, PlayerGuid, PlayerState, LEGACY_KEY_HAND_OFF},
    },
    input::{PlayerCommand, RunwaySelection, ServerInput, TeamSelection},
    network::encoding::NetworkedBytes,
    replay::file::ReplayFile,
    world::World,
};

const REPLAY: &[u8] = include_bytes!("../test_data/classic_d8dd_2026-11-30.lento");
const BOMB_KILL_DISTANCE: i32 = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
enum KeyHandOff {
    Legacy,
    Original,
}

fn use_key_hand_off(hand_off: KeyHandOff) {
    LEGACY_KEY_HAND_OFF.with(|legacy| legacy.set(hand_off == KeyHandOff::Legacy));
}

type Bounds = (i16, i16, i16, i16);

fn bounds(b: &BoundingBox) -> Bounds {
    (b.x, b.y, b.width, b.height)
}

struct Flight {
    takeoff_tick: u32,
    end_tick: u32,
    runway: RunwayId,
    plane_type: PlaneType,
    bail_tick: Option<u32>,
    path: Vec<Bounds>,
    bomb_death: Option<u32>,
}

struct Observation {
    plane: Option<BoundingBox>,
    bailed: bool,
    bomb_death: bool,
}

struct Tracker {
    guid: PlayerGuid,
    man: Option<BoundingBox>,
    bombs: BTreeMap<String, BoundingBox>,
}

impl Tracker {
    fn new(guid: PlayerGuid) -> Self {
        Self {
            guid,
            man: None,
            bombs: BTreeMap::new(),
        }
    }

    fn observe(&mut self, world: &World) -> Observation {
        let controlling = world
            .get_player_from_guid(&self.guid)
            .and_then(|(_, p)| p.get_controlling());
        let plane = match controlling {
            Some(ControllingEntity::Plane(id)) => {
                world.planes.get(id).map(|p| p.get_collision_bounds())
            }
            _ => None,
        };
        let man = match controlling {
            Some(ControllingEntity::Man(id)) => world.men.get(id).map(|m| m.get_collision_bounds()),
            _ => None,
        };
        let bombs: BTreeMap<String, BoundingBox> = world
            .bombs
            .get_map()
            .iter()
            .map(|(id, b)| (format!("{id:?}"), b.get_collision_bounds()))
            .collect();

        let bailed = self.man.is_none() && man.is_some() && plane.is_none();
        let bomb_death = match (self.man, man) {
            (Some(previous), None) => self
                .bombs
                .iter()
                .filter(|(id, _)| !bombs.contains_key(*id))
                .any(|(_, bomb)| distance(bomb, &previous) <= BOMB_KILL_DISTANCE),
            _ => false,
        };

        self.man = man;
        self.bombs = bombs;
        Observation {
            plane,
            bailed,
            bomb_death,
        }
    }
}

fn distance(a: &BoundingBox, b: &BoundingBox) -> i32 {
    let ax = a.x as i32 + a.width as i32 / 2;
    let ay = a.y as i32 + a.height as i32 / 2;
    let bx = b.x as i32 + b.width as i32 / 2;
    let by = b.y as i32 + b.height as i32 / 2;
    (ax - bx).abs().max((ay - by).abs())
}

fn load_replay() -> ReplayFile {
    ReplayFile::from_bytes(REPLAY).unwrap().1
}

fn new_world(replay: &ReplayFile) -> World {
    let mut world = World::new();
    world.load_level(&replay.level_data);
    world.set_round_settings(replay.game_time_minutes, replay.intermission_seconds);
    world.set_game_mode(replay.game_mode);
    world.set_rules(replay.rules);
    world
}

fn player_guid(replay: &ReplayFile) -> PlayerGuid {
    assert_eq!(replay.player_guids.len(), 1);
    replay.player_guids.keys().next().unwrap().clone()
}

fn record_original(replay: &ReplayFile) -> Vec<Flight> {
    let guid = player_guid(replay);
    let total = *replay.ticks.keys().max().unwrap();
    use_key_hand_off(KeyHandOff::Legacy);
    let mut world = new_world(replay);
    let mut tracker = Tracker::new(guid.clone());
    let mut flights: Vec<Flight> = vec![];
    let mut current_plane = None;

    for tick in 1..=total {
        world.simulate_until(replay, Some(tick), false);
        let observed = tracker.observe(&world);

        let controlling = world
            .get_player_from_guid(&guid)
            .and_then(|(_, p)| p.get_controlling());
        if let Some(ControllingEntity::Plane(id)) = controlling {
            if current_plane != Some(id) {
                current_plane = Some(id);
                let plane = world.planes.get(id).unwrap();
                if let Some(last) = flights.last_mut() {
                    last.end_tick = tick;
                }
                flights.push(Flight {
                    takeoff_tick: tick,
                    end_tick: total,
                    runway: plane.get_runway().unwrap(),
                    plane_type: plane.get_plane_type(),
                    bail_tick: None,
                    path: vec![],
                    bomb_death: None,
                });
            }
        }

        if let Some(flight) = flights.last_mut() {
            if flight.bail_tick.is_none() {
                if let Some(bounds) = observed.plane {
                    flight.path.push(self::bounds(&bounds));
                }
            }
            if observed.bailed && flight.bail_tick.is_none() {
                flight.bail_tick = Some(tick);
            }
            if observed.bomb_death {
                flight.bomb_death = Some(tick);
            }
        }
    }

    flights
}

struct ScenarioResult {
    path: Vec<Bounds>,
    bail_offset: Option<u32>,
    bomb_death_offset: Option<u32>,
}

fn run_scenario(replay: &ReplayFile, flight: &Flight, hand_off: KeyHandOff) -> ScenarioResult {
    use_key_hand_off(hand_off);
    let guid = player_guid(replay);
    let add_player = replay.ticks[&1]
        .iter()
        .find_map(|c| match &c.command {
            PlayerCommand::AddPlayer(data) => Some(data.clone()),
            _ => None,
        })
        .unwrap();
    let team = replay
        .ticks
        .values()
        .flatten()
        .find_map(|c| match &c.command {
            PlayerCommand::PlayerChooseTeam(selection) => selection.team,
            _ => None,
        })
        .unwrap();

    let mut world = new_world(replay);
    let input = |command: PlayerCommand| ServerInput {
        player_guid: guid.clone(),
        command,
    };

    world.tick(vec![input(PlayerCommand::AddPlayer(add_player))]);
    world.tick(vec![input(PlayerCommand::PlayerChooseTeam(
        TeamSelection { team: Some(team) },
    ))]);
    for _ in 0..500 {
        let state = world.get_player_from_guid(&guid).unwrap().1.get_state();
        if state == PlayerState::ChoosingRunway {
            break;
        }
        world.tick(vec![]);
    }

    world.tick(vec![input(PlayerCommand::PlayerChooseRunway(
        RunwaySelection {
            runway_id: flight.runway,
            plane_type: flight.plane_type,
        },
    ))]);
    let launched = matches!(
        world
            .get_player_from_guid(&guid)
            .and_then(|(_, p)| p.get_controlling()),
        Some(ControllingEntity::Plane(_))
    );
    assert!(
        launched,
        "scenario at tick {} failed to take off",
        flight.takeoff_tick
    );

    let mut tracker = Tracker::new(guid.clone());
    tracker.observe(&world);
    let mut result = ScenarioResult {
        path: vec![],
        bail_offset: None,
        bomb_death_offset: None,
    };
    if let Some(bounds) = tracker.observe(&world).plane {
        result.path.push(self::bounds(&bounds));
    }

    for tick in (flight.takeoff_tick + 1)..flight.end_tick {
        let commands: Vec<ServerInput> = replay
            .ticks
            .get(&tick)
            .into_iter()
            .flatten()
            .filter(|c| matches!(c.command, PlayerCommand::PlayerKeyboard(_)))
            .map(|c| input(c.command.clone()))
            .collect();
        world.tick(commands);
        let observed = tracker.observe(&world);
        let offset = tick - flight.takeoff_tick;

        if result.bail_offset.is_none() {
            if let Some(bounds) = observed.plane {
                result.path.push(self::bounds(&bounds));
            }
        }
        if observed.bailed && result.bail_offset.is_none() {
            result.bail_offset = Some(offset);
        }
        if observed.bomb_death && result.bomb_death_offset.is_none() {
            result.bomb_death_offset = Some(offset);
        }
    }

    result
}

#[test]
fn every_takeoff_replayed_fresh_matches_the_recording() {
    let replay = load_replay();
    let flights = record_original(&replay);

    let recorded_deaths: Vec<u32> = flights.iter().filter_map(|f| f.bomb_death).collect();
    assert_eq!(
        recorded_deaths,
        vec![1241, 1670, 2384, 2855, 3282, 3895, 4120, 4370, 4916]
    );

    for flight in &flights {
        let scenario = run_scenario(&replay, flight, KeyHandOff::Legacy);

        let compared = flight.path.len().min(scenario.path.len());
        assert!(compared > 0);
        assert_eq!(
            &scenario.path[..compared],
            &flight.path[..compared],
            "flight from tick {} did not reproduce the recorded path",
            flight.takeoff_tick
        );
        assert_eq!(
            scenario.bail_offset,
            flight.bail_tick.map(|t| t - flight.takeoff_tick),
            "flight from tick {} bailed at a different time",
            flight.takeoff_tick
        );
        assert_eq!(
            scenario.bomb_death_offset,
            flight.bomb_death.map(|t| t - flight.takeoff_tick),
            "flight from tick {} did not reproduce the recorded outcome",
            flight.takeoff_tick
        );
    }
}

#[test]
fn every_takeoff_with_original_key_hand_off() {
    let replay = load_replay();
    let flights = record_original(&replay);

    let mut bomb_deaths = vec![];
    for flight in &flights {
        let scenario = run_scenario(&replay, flight, KeyHandOff::Original);
        assert_eq!(
            scenario.bail_offset,
            flight.bail_tick.map(|t| t - flight.takeoff_tick),
            "flight from tick {} bailed at a different time",
            flight.takeoff_tick
        );
        if let Some(offset) = scenario.bomb_death_offset {
            bomb_deaths.push(flight.takeoff_tick + offset);
        }
    }

    assert_eq!(bomb_deaths, vec![2384, 2855]);
}
