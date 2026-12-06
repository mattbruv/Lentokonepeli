mod utils;

use dogfight::{
    bots::{add_bot_request_from_string, BotManager},
    entities::world_info::GameMode,
    input::{game_input_from_string, is_valid_command, ServerInput},
    level::parse_level_to_json,
    network::{
        encoding::{DeltaState, NetworkedBytes},
        game_events_from_stream, game_events_to_json, game_events_to_stream,
        player_command_json_from_binary, player_command_json_to_binary,
    },
    output::ServerOutput,
    replay::{
        events::get_replay_summary,
        file::{get_build_version, get_commit_version, get_replay_version, ReplayFile},
    },
    rules::{default_rules_json, sanitize_rules_json, GameRules},
    world::{self, World},
};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

const CHECKPOINT_INTERVAL: u32 = 500;

fn parse_game_mode(mode: &str) -> GameMode {
    match mode {
        "Rounds" => GameMode::Rounds,
        _ => GameMode::Normal,
    }
}

#[wasm_bindgen]
extern "C" {
    fn alert();

    #[wasm_bindgen(js_namespace = Date)]
    fn now() -> f64;
}

#[wasm_bindgen]
pub struct DogfightWeb {
    world: World,
    replay: Option<ReplayFile>,
    bots: BotManager,
    pending_input: Vec<ServerInput>,
    encoder: DeltaState,
    decoder: DeltaState,
    checkpoints: BTreeMap<u32, World>,
    record_collision_hits: bool,
}

#[wasm_bindgen]
impl DogfightWeb {
    pub fn new() -> Self {
        utils::set_panic_hook();

        Self {
            world: World::new(),
            replay: None,
            bots: BotManager::new(),
            pending_input: vec![],
            encoder: DeltaState::default(),
            decoder: DeltaState::default(),
            checkpoints: BTreeMap::new(),
            record_collision_hits: false,
        }
    }

    pub fn load_level(&mut self, world: String) {
        self.world.load_level(&world);
        self.reset_stream();
    }

    pub fn reset_stream(&mut self) {
        self.encoder.clear();
        self.decoder.clear();
    }

    pub fn load_replay(&mut self, bytes: Vec<u8>) -> () {
        if let Some((_, replay)) = ReplayFile::from_bytes(&bytes) {
            self.world = World::new();
            self.world.sync_bullet_positions = true;
            self.world.record_collision_hits = self.record_collision_hits;
            self.world.record_replay_input = false;
            self.bots = BotManager::new();
            self.world.load_level(&replay.level_data);
            self.world
                .set_round_settings(replay.game_time_minutes, replay.intermission_seconds);
            self.world.set_game_mode(replay.game_mode);
            self.world.set_rules(replay.rules);
            self.replay = Some(replay);
            self.checkpoints.clear();
            self.checkpoints.insert(0, self.world.checkpoint());
            self.reset_stream();
        }
    }

    pub fn set_record_collision_hits(&mut self, enabled: bool) {
        self.record_collision_hits = enabled;
        self.world.record_collision_hits = enabled;
    }

    fn advance_replay(&mut self, until_tick: u32, flush_changed_state: bool) {
        let Some(replay) = &self.replay else {
            return;
        };
        while self.world.get_tick() < until_tick {
            let next = self.world.get_tick() + 1;
            self.world
                .simulate_until(replay, Some(next), flush_changed_state);
            if next % CHECKPOINT_INTERVAL == 0 && !self.checkpoints.contains_key(&next) {
                self.checkpoints.insert(next, self.world.checkpoint());
            }
        }
    }

    pub fn set_round_settings(&mut self, game_time_minutes: u16, intermission_seconds: u16) {
        self.world
            .set_round_settings(game_time_minutes, intermission_seconds);
    }

    pub fn set_game_mode(&mut self, mode: &str) {
        self.world.set_game_mode(parse_game_mode(mode));
    }

    pub fn set_rules(&mut self, rules_json: &str) {
        self.world
            .set_rules(GameRules::from_json(rules_json).unwrap_or_default());
    }

    pub fn get_rules(&self) -> String {
        self.world.rules.to_json()
    }

    pub fn default_rules(&self) -> String {
        default_rules_json()
    }

    pub fn sanitize_rules(&self, rules_json: &str) -> String {
        sanitize_rules_json(rules_json)
    }

    pub fn change_game(
        &mut self,
        level: String,
        mode: &str,
        game_time_minutes: u16,
        intermission_seconds: u16,
        rules_json: &str,
    ) {
        let (world, rejoin) = self.world.restarted(
            &level,
            parse_game_mode(mode),
            game_time_minutes,
            intermission_seconds,
            GameRules::from_json(rules_json).unwrap_or_default(),
        );
        self.world = world;
        self.reset_stream();
        self.world.set_replay_start_time(now() as u64);
        self.bots.reset();
        self.pending_input = rejoin;
    }

    pub fn init(&mut self) {
        self.world.init();
        self.world.set_replay_start_time(now() as u64);
    }

    pub fn get_build_version(&self) -> String {
        get_build_version()
    }

    pub fn get_commit(&self) -> String {
        get_commit_version().to_string()
    }

    pub fn get_replay_summary(&self, bytes: Vec<u8>) -> String {
        get_replay_summary(bytes)
    }

    pub fn get_replay_version(&self, bytes: Vec<u8>) -> String {
        get_replay_version(bytes)
    }

    pub fn parse_level(&self, level_str: &str) -> String {
        parse_level_to_json(level_str)
    }

    pub fn get_replay_file(&self) -> Vec<u8> {
        self.world.get_replay_file_bytes()
    }

    pub fn is_valid_command(&self, command_json: &str) -> bool {
        is_valid_command(command_json)
    }

    pub fn player_command_to_binary(&self, command_json: &str) -> Vec<u8> {
        player_command_json_to_binary(command_json)
    }

    pub fn player_command_from_binary(&self, binary: Vec<u8>) -> String {
        player_command_json_from_binary(&binary)
    }

    pub fn tick(&mut self, input_json: String) -> () {
        let mut input: Vec<ServerInput> = self.pending_input.drain(..).collect();
        input.extend(game_input_from_string(input_json));
        input.extend(self.bots.tick(&self.world));
        self.world.tick(input);
    }

    pub fn add_bot(&mut self, request_json: &str) -> bool {
        match add_bot_request_from_string(request_json) {
            Some(request) => self.bots.add_bot(request),
            None => false,
        }
    }

    pub fn remove_bot(&mut self, guid: &str) -> bool {
        self.bots.remove_bot(&guid.into())
    }

    pub fn get_bots(&self) -> String {
        self.bots.bots_json()
    }

    pub fn load_replay_until(&mut self, until_tick: u32) -> () {
        if self.replay.is_none() {
            return;
        }
        let current = self.world.get_tick();
        if let Some((&tick, checkpoint)) = self.checkpoints.range(..=until_tick).next_back() {
            if current > until_tick || current < tick {
                self.world = checkpoint.resume();
            }
        }
        self.world.record_collision_hits = false;
        self.advance_replay(until_tick, true);
        self.world.record_collision_hits = self.record_collision_hits;
        self.reset_stream();
    }

    pub fn tick_replay(&mut self) -> () {
        let next = self.world.get_tick() + 1;
        self.advance_replay(next, false);
    }

    pub fn flush_changed_state(&mut self) -> Vec<u8> {
        let changed_state = self.world.flush_changed_state();
        game_events_to_stream(&changed_state, &mut self.encoder, false)
    }

    pub fn get_full_state(&mut self) -> Vec<u8> {
        let all_state = self.world.get_full_state();
        let out = vec![ServerOutput::EntityChanges(all_state)];
        game_events_to_stream(&out, &mut self.encoder, true)
    }

    pub fn inspect(&self, x: i16, y: i16, radius: i16) -> String {
        self.world.inspect_json(x, y, radius)
    }

    pub fn get_player_keys(&self, guid: &str) -> String {
        self.world.player_keys_json(guid)
    }

    pub fn debug_terrain(&self) -> String {
        self.world.debug(true, false)
    }

    pub fn debug_dynamic(&self) -> String {
        self.world.debug(false, true)
    }

    pub fn debug_collision_hits(&self) -> String {
        self.world.collision_hits_json()
    }

    pub fn game_events_from_binary(&mut self, binary: Vec<u8>) -> String {
        let events = game_events_from_stream(&binary, &mut self.decoder);
        game_events_to_json(&events)
    }
}

#[cfg(test)]
mod replay_seek_tests {
    use super::*;
    use dogfight::{
        bots::{AddBotRequest, BotDifficulty},
        entities::{player::PlayerGuid, types::Team},
    };

    const CLASSIC: &str = r#"classic
layer1=...H.....H.....H.....H.....H.....H.....H.....H...
layer2=...R.........................................l...
layer3=........R...............................l........
layer4=...F....T...............................t....f...
layer5=\<#############################################>/
designer=polofel"#;

    fn recorded_game(ticks: u32) -> Vec<u8> {
        let mut world = World::new();
        world.load_level(CLASSIC);
        world.set_round_settings(0, 20);
        world.set_game_mode(GameMode::Normal);
        let mut bots = BotManager::new();
        for i in 0..12 {
            bots.add_bot(AddBotRequest {
                guid: PlayerGuid::from(format!("bot{i}").as_str()),
                name: format!("bot{i}"),
                team: Some(if i % 2 == 0 {
                    Team::Centrals
                } else {
                    Team::Allies
                }),
                difficulty: BotDifficulty::Hard,
            });
        }
        for _ in 0..ticks {
            let input = bots.tick(&world);
            world.tick(input);
        }
        world.get_replay_file_bytes()
    }

    fn state(engine: &DogfightWeb) -> Vec<u8> {
        engine.world.get_full_state().to_bytes()
    }

    fn fresh_state_at(bytes: &[u8], tick: u32) -> Vec<u8> {
        let mut fresh = DogfightWeb::new();
        fresh.load_replay(bytes.to_vec());
        fresh.checkpoints.clear();
        fresh.load_replay_until(tick);
        assert_eq!(fresh.world.get_tick(), tick);
        state(&fresh)
    }

    #[test]
    fn seeking_through_checkpoints_matches_simulating_from_the_start() {
        let bytes = recorded_game(4_000);
        let mut engine = DogfightWeb::new();
        engine.load_replay(bytes.clone());

        for tick in [
            3_200, 3_199, 3_190, 120, 2_501, 2_500, 2_499, 3_999, 1, 0, 1_750,
        ] {
            engine.load_replay_until(tick);
            assert_eq!(engine.world.get_tick(), tick);
            assert_eq!(
                state(&engine),
                fresh_state_at(&bytes, tick),
                "seek to {tick}"
            );
        }
    }

    #[test]
    fn playback_after_a_seek_matches_simulating_from_the_start() {
        let bytes = recorded_game(3_000);
        let mut engine = DogfightWeb::new();
        engine.load_replay(bytes.clone());

        engine.load_replay_until(2_600);
        for _ in 0..150 {
            engine.tick_replay();
            engine.flush_changed_state();
        }
        assert_eq!(state(&engine), fresh_state_at(&bytes, 2_750));

        engine.load_replay_until(2_749);
        engine.tick_replay();
        assert_eq!(state(&engine), fresh_state_at(&bytes, 2_750));
    }

    #[test]
    fn checkpoints_are_saved_every_interval_while_playing_and_seeking() {
        let bytes = recorded_game(3_000);
        let mut engine = DogfightWeb::new();
        engine.load_replay(bytes);
        assert_eq!(
            engine.checkpoints.keys().copied().collect::<Vec<_>>(),
            vec![0]
        );

        for _ in 0..1_200 {
            engine.tick_replay();
        }
        engine.load_replay_until(2_100);
        let expected: Vec<u32> = (0..=2_000).step_by(CHECKPOINT_INTERVAL as usize).collect();
        assert_eq!(
            engine.checkpoints.keys().copied().collect::<Vec<_>>(),
            expected
        );
    }

    #[test]
    fn replay_playback_does_not_record_its_own_inputs() {
        let bytes = recorded_game(2_000);
        let mut engine = DogfightWeb::new();
        engine.load_replay(bytes);
        for _ in 0..1_500 {
            engine.tick_replay();
        }
        engine.load_replay_until(1_900);
        assert!(engine.world.replay_file.ticks.is_empty());
        assert!(engine
            .checkpoints
            .values()
            .all(|c| c.replay_file.ticks.is_empty()));
    }

    #[test]
    fn collision_hits_are_only_recorded_when_enabled() {
        let bytes = recorded_game(3_000);
        let mut engine = DogfightWeb::new();
        engine.load_replay(bytes);
        assert!(!engine.world.record_collision_hits);
        engine.set_record_collision_hits(true);
        engine.load_replay_until(1_000);
        assert!(engine.world.record_collision_hits);
        engine.set_record_collision_hits(false);
        engine.load_replay_until(500);
        assert!(!engine.world.record_collision_hits);
    }
}
