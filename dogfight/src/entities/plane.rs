use crate::inspect::{InspectOwner, PlaneInspect};
use crate::rules::GameRules;
use std::{borrow::Cow, f64::consts::PI};

use dogfight_macros::{EnumBytes, Networked};
use image::RgbaImage;
use serde::Deserialize;

use crate::{
    collision::{BoundingBox, SolidEntity},
    game_event::{KillEvent, KillMethod},
    images::{
        rotate_image, shared_image, shared_rotateable_image, SharedImage, PLANE4, PLANE5, PLANE6,
        PLANE7, PLANE8, PLANE9,
    },
    input::PlayerKeyboard,
    math::{direction_to_radians, get_client_percentage, radians_to_direction},
    network::{property::Property, EntityProperties, NetworkedEntity},
    tick_actions::{Action, RemoveData},
    world::RESOLUTION,
};

use super::{
    bomb::Bomb,
    bullet::{Bullet, BulletOrigin},
    container::{PlaneId, PlayerId, RunwayId},
    entity::Entity,
    man::Man,
    player::ControllingEntity,
    runway::{Runway, RunwayReservation},
    types::{EntityType, Facing, Team},
};

const MAX_Y: i16 = -570;
const LANDING_SPEED: f64 = 100.0;
// const SKY_HEIGHT: i16 = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, EnumBytes)]
#[ts(export)]
pub enum PlaneType {
    Albatros = 4,
    Junkers = 5,
    Fokker = 6,
    Bristol = 7,
    Salmson = 8,
    Sopwith = 9,
}

impl PlaneType {
    pub fn for_team(team: Team, index: u8) -> PlaneType {
        match (team, index % 3) {
            (Team::Centrals, 0) => PlaneType::Albatros,
            (Team::Centrals, 1) => PlaneType::Junkers,
            (Team::Centrals, _) => PlaneType::Fokker,
            (Team::Allies, 0) => PlaneType::Bristol,
            (Team::Allies, 1) => PlaneType::Salmson,
            (Team::Allies, _) => PlaneType::Sopwith,
        }
    }

    pub fn team(&self) -> Team {
        match self {
            PlaneType::Albatros | PlaneType::Junkers | PlaneType::Fokker => Team::Centrals,
            PlaneType::Bristol | PlaneType::Salmson | PlaneType::Sopwith => Team::Allies,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS, EnumBytes)]
#[ts(export)]
pub enum PlaneMode {
    Flying = 0,    // 0
    Landing = 1,   // 1
    Landed = 2,    // 2
    TakingOff = 3, // 3
    Falling = 4,   // 4
    // There is no 5th enum in the original game, what could this have been?...
    Dodging = 6, // 6
}

/*
    this.keyMap.put(PLANE_UP, new int[] { 37 });
    this.keyMap.put(PLANE_DOWN, new int[] { 39 });
    this.keyMap.put(PLANE_SHOOT, new int[] { 17, 45 });
    this.keyMap.put(PLANE_BOMB, new int[] { 16, 46, 66 });
    this.keyMap.put(PLANE_MOTOR, new int[] { 40 });
    this.keyMap.put(PLANE_FLIP, new int[] { 38 });
    this.keyMap.put(PLANE_JUMP, new int[] { 32 });
*/

#[derive(Networked, Clone)]
pub struct Plane {
    downed_by: Option<PlayerId>,
    player_id: PlayerId,
    x: i32,
    y: i32,
    team: Property<Team>,
    #[delta]
    client_x: Property<i16>,
    #[delta]
    client_y: Property<i16>,
    direction: Property<u8>,
    client_fuel: Property<u8>,
    client_ammo: Property<u8>,
    client_health: Property<u8>,
    total_bombs: Property<u8>,
    plane_type: Property<PlaneType>,
    mode: Property<PlaneMode>,
    motor_on: Property<bool>,
    flipped: Property<bool>,

    // Random shit
    last_flip_ms: i32,
    flip_delay_ms: i32,

    last_shot_ms: i32,

    last_bomb_ms: i32,
    bomb_delay_ms: i32,

    rules: GameRules,

    last_motor_on_ms: i32,
    motor_on_delay_ms: i32,

    total_fuel: i32,
    fuel_counter: i32,

    total_ammo: i32,
    total_health: i32,

    takeoff_counter: i32,
    dodge_counter: i32,

    runway: Option<RunwayId>,

    // Physical Model
    air_resistance: f64,
    gravity: f64,
    gravity_pull: f64,
    speed: f64,
    angle: f64,

    image_albatros: SharedImage,
    image_junkers: SharedImage,
    image_fokker: SharedImage,
    image_bristol: SharedImage,
    image_salmson: SharedImage,
    image_sopwith: SharedImage,

    image_albatros_rotateable: SharedImage,
    image_junkers_rotateable: SharedImage,
    image_fokker_rotateable: SharedImage,
    image_bristol_rotateable: SharedImage,
    image_salmson_rotateable: SharedImage,
    image_sopwith_rotateable: SharedImage,

    rotated_image: SharedImage,
    rotated_key: Option<(PlaneType, u8, bool)>,
}

impl Plane {
    pub fn new(
        owner_id: PlayerId,
        team: Team,
        plane_type: PlaneType,
        runway_id: RunwayId,
        runway: &Runway,
        rules: &GameRules,
    ) -> Plane {
        let mut plane = Plane {
            downed_by: None,
            player_id: owner_id,
            plane_type: Property::new(plane_type),
            x: 0,
            y: 0,
            team: Property::new(team),
            client_x: Property::new(0),
            client_y: Property::new(0),
            client_fuel: Property::new(0),
            client_ammo: Property::new(0),
            client_health: Property::new(0),
            direction: Property::new(0),
            total_bombs: Property::new(0),
            mode: Property::new(PlaneMode::Flying),
            motor_on: Property::new(true),
            flipped: Property::new(false),

            // random shit
            fuel_counter: 100,
            total_fuel: 0,

            total_ammo: 0,
            total_health: 0,

            last_flip_ms: i32::MAX,
            flip_delay_ms: 200,

            last_bomb_ms: i32::MAX,
            bomb_delay_ms: rules.plane(plane_type).bomb_delay_ms as i32,

            rules: *rules,

            last_shot_ms: i32::MAX,

            last_motor_on_ms: i32::MAX,
            motor_on_delay_ms: 200,

            takeoff_counter: 0,
            dodge_counter: 0,

            runway: Some(runway_id),

            // Physical Model
            air_resistance: 1.0,
            gravity: 6.0,
            gravity_pull: 0.04908738521234052,
            speed: 0.0,
            angle: 0.0, // This should probably be named radians

            image_albatros_rotateable: shared_rotateable_image(PLANE4),
            image_junkers_rotateable: shared_rotateable_image(PLANE5),
            image_fokker_rotateable: shared_rotateable_image(PLANE6),
            image_bristol_rotateable: shared_rotateable_image(PLANE7),
            image_salmson_rotateable: shared_rotateable_image(PLANE8),
            image_sopwith_rotateable: shared_rotateable_image(PLANE9),

            image_albatros: shared_image(PLANE4),
            image_junkers: shared_image(PLANE5),
            image_fokker: shared_image(PLANE6),
            image_bristol: shared_image(PLANE7),
            image_salmson: shared_image(PLANE8),
            image_sopwith: shared_image(PLANE9),

            rotated_image: shared_rotateable_image(PLANE4),
            rotated_key: None,
        };

        plane.park(runway);

        plane.set_fuel(plane.get_max_fuel());
        plane.set_ammo(plane.get_max_ammo());
        plane.set_health(plane.get_max_health());
        plane.total_bombs.set(plane.get_max_bombs());
        plane.motor_on.set(true);
        plane.set_mode(PlaneMode::TakingOff);

        plane
    }

    pub fn set_position(&mut self, x: i16, y: i16) {
        self.x = x as i32 * RESOLUTION;
        self.y = y as i32 * RESOLUTION;
        self.client_x.set(x);
        self.client_y.set(y);
    }

    pub fn get_direction(&self) -> u8 {
        *self.direction.get()
    }

    pub fn tick(
        &mut self,
        my_id: &PlaneId,
        controlling_player: Option<PlayerId>,
        runway: Option<(RunwayId, &Runway)>,
        keyboard: Option<&PlayerKeyboard>,
    ) -> Vec<Action> {
        let mut actions = vec![];

        // log(&format!("ticking plane! {:?}", self.mode.get()).into());

        // Add a tick to our counters
        self.last_bomb_ms = self.last_bomb_ms.saturating_add(10);
        self.last_flip_ms = self.last_flip_ms.saturating_add(10);
        self.last_shot_ms = self.last_shot_ms.saturating_add(10);
        self.last_motor_on_ms = self.last_motor_on_ms.saturating_add(10);

        match self.mode.get() {
            PlaneMode::Flying => self.tick_flying(my_id, keyboard, &mut actions),
            PlaneMode::Landing => {
                self.tick_landing(my_id, controlling_player, runway, &mut actions)
            }
            PlaneMode::Landed => self.tick_landed(keyboard),
            PlaneMode::TakingOff => self.tick_takeoff(),
            PlaneMode::Falling => self.tick_falling(my_id, keyboard, &mut actions),
            PlaneMode::Dodging => self.tick_dodging(),
        };

        actions
    }

    fn tick_dodging(&mut self) {
        if *self.motor_on.get() {
            self.drain_fuel();
            self.accelerate();
        }

        self.run();

        self.x += (100.0 * self.angle.cos() * self.speed / 100.0) as i32;
        self.client_x.set((self.x / RESOLUTION) as i16);

        self.y += (100.0 * self.angle.sin() * self.speed / 100.0) as i32;
        self.client_y.set((self.y / RESOLUTION) as i16);

        self.direction.set(radians_to_direction(self.angle));

        self.dodge_counter += 1;

        if self.dodge_counter > 40 {
            self.mode.set(PlaneMode::Flying);
            self.dodge_counter = 0;
        } else if self.dodge_counter == 10 {
            self.flipped.set(!self.flipped.get());
        } else if self.dodge_counter == 20 {
            self.flipped.set(!self.flipped.get());
        } else if self.dodge_counter == 30 {
            self.flipped.set(!self.flipped.get());
        }
    }

    fn tick_falling(
        &mut self,
        my_id: &PlaneId,
        keyboard: Option<&PlayerKeyboard>,
        actions: &mut Vec<Action>,
    ) {
        self.run();

        // this.x += (int)(100.0D * Math.cos(this.physicalModel.angle) * this.physicalModel.speed / 100.0D);
        // this.y += (int)(100.0D * Math.sin(this.physicalModel.angle) * this.physicalModel.speed / 100.0D);
        // this.direction = ((int)(this.physicalModel.angle * 256.0D / 6.283185307179586D));
        self.x += (100.0 * self.angle.cos() * self.speed / 100.0) as i32;
        self.client_x.set((self.x / RESOLUTION) as i16);

        self.y += (100.0 * self.angle.sin() * self.speed / 100.0) as i32;
        self.client_y.set((self.y / RESOLUTION) as i16);

        self.direction.set(radians_to_direction(self.angle));

        if let Some(keys) = keyboard {
            if keys.space {
                self.spawn_man_action(*self.team.get(), my_id, actions);
            }
        }
    }

    fn park(&mut self, runway: &Runway) -> () {
        self.set_client_x(runway.get_start_x() + self.half_canvas_width() as i16);
        self.set_client_y(runway.get_start_y() - self.get_bottom_height());

        if runway.get_facing() == Facing::Left {
            self.set_angle(PI);
            self.flipped.set(true);
        } else {
            self.set_angle(0.0);
            self.flipped.set(false);
        }

        self.speed = 0.0;
        self.fuel_counter = 100;
    }

    fn tick_takeoff(&mut self) {
        self.accelerate();

        self.takeoff_counter += 1;

        if self.takeoff_counter == 65 || self.takeoff_counter == 75 {
            if *self.flipped.get() {
                self.steer_up();
            } else {
                self.steer_down();
            }
        } else if self.takeoff_counter == 60 || self.takeoff_counter == 70 {
            if *self.flipped.get() {
                self.steer_up();
            } else {
                self.steer_down();
            }
            self.y -= 100;
            self.client_y.set((self.y / RESOLUTION) as i16);
        }

        // Fly! Free bird
        if self.takeoff_counter >= 70 {
            self.mode.set(PlaneMode::Flying);
            self.runway = None;
            self.takeoff_counter = 0;
        }

        self.direction.set(radians_to_direction(self.angle));

        if self.speed != 0.0 {
            self.x += (100.0 * self.angle.cos() * self.speed / 100.0) as i32;
            self.client_x.set((self.x / RESOLUTION) as i16);
        }
    }

    fn tick_landed(&mut self, keyboard: Option<&PlayerKeyboard>) {
        if let Some(keys) = keyboard {
            //
            if keys.down && self.last_motor_on_ms > self.motor_on_delay_ms {
                self.motor_on.set(!self.motor_on.get());
                self.last_motor_on_ms = 0;
                self.mode.set(PlaneMode::TakingOff);
            }
        }
    }

    fn tick_landing(
        &mut self,
        my_id: &PlaneId,
        controlling_player: Option<PlayerId>,
        maybe_runway: Option<(RunwayId, &Runway)>,
        actions: &mut Vec<Action>,
    ) {
        // if going faster than 100, slow down
        if self.speed > LANDING_SPEED {
            self.speed -= 3.0;
        }
        // if going slower than 100, speed up.
        if self.speed < LANDING_SPEED {
            self.speed += 3.0;
        }
        // if we're within a range of 3 from 100, set to 100.
        if (self.speed - 100.0).abs() < 3.0 {
            self.speed = 100.0;
        }

        if self.speed != 0.0 {
            self.x += (100.0 * self.angle.cos() * self.speed / 100.0) as i32;
            self.client_x.set((self.x / RESOLUTION) as i16);
        }

        if let Some((runway_id, runway)) = maybe_runway {
            let runway_x = runway.get_start_x() as i32;
            let plane_x = self.java_x() / RESOLUTION;
            let landed = match runway.get_facing() {
                Facing::Right => plane_x <= runway_x,
                Facing::Left => plane_x >= runway_x,
            };

            if landed {
                self.set_mode(PlaneMode::Landed);
                actions.push(Action::LandPlane(controlling_player, runway_id, *my_id));
            }
        }
    }

    fn tick_flying(
        &mut self,
        my_id: &PlaneId,
        keyboard: Option<&PlayerKeyboard>,
        actions: &mut Vec<Action>,
    ) {
        // Apply player key logic if pressed
        if let Some(keys) = keyboard {
            // check if we're flipped
            if keys.up && self.last_flip_ms > self.flip_delay_ms {
                self.flipped.set(!self.flipped.get());
                self.last_flip_ms = 0;
            }

            // PLANE_DOWN = 39 = right = steer_up
            if keys.right {
                self.steer_up();
            }

            // PLANE_UP = 37 = left = steer_down
            if keys.left {
                self.steer_down();
            }

            // PLANE_MOTOR = 40 = down
            if keys.down && self.last_motor_on_ms > self.motor_on_delay_ms && self.fuel_counter > 0
            {
                self.motor_on.set(!self.motor_on.get());
                self.last_motor_on_ms = 0;
            }

            // If we are flying within bounds
        }

        let java_x = self.java_x() / RESOLUTION;
        if *self.motor_on.get() && java_x < 20_000 && java_x > -20_000 {
            self.drain_fuel();
            self.accelerate();
        }

        self.run();

        // update coordinates and angle
        if self.speed != 0.0 {
            // TODO: this should probably be speed per pixel instead, it's distinct
            let res = RESOLUTION as f64;
            //log(&format!("x before: {}", self.x).into());
            //log(&format!("y before: {}", self.y).into());

            self.x += (res * self.angle.cos() * self.speed / res) as i32;
            self.y += (res * self.angle.sin() * self.speed / res) as i32;

            //log(&format!("x after: {}", self.x).into());
            //log(&format!("y after: {}", self.y).into());
            self.client_x.set((self.x / RESOLUTION) as i16);
            self.client_y.set((self.y / RESOLUTION) as i16);
        }

        self.direction.set(radians_to_direction(self.angle));

        // Process things like shooting/bombs after we've updated our coords.

        if let Some(keys) = keyboard {
            // Shoot bullets
            if self.rules.plane_guns
                && keys.ctrl
                && (self.last_shot_ms > self.get_shoot_delay())
                && self.total_ammo > 0
            {
                self.last_shot_ms = 0;
                let new_ammo_amount = if self.rules.unlimited_ammo {
                    self.total_ammo
                } else {
                    self.total_ammo - 1
                };

                let (i3, i4) = self.bullet_spawn(&self.flight_state());
                self.set_ammo(new_ammo_amount);

                actions.push(Action::SpawnBullet(Bullet::new(
                    self.player_id,
                    BulletOrigin::Plane(*my_id),
                    i3,
                    i4,
                    self.angle,
                    self.speed / 100.0,
                )));
            }

            // Bombs away
            if self.rules.bombs
                && keys.shift
                && self.last_bomb_ms > self.bomb_delay_ms
                && *self.total_bombs.get() > 0
            {
                self.last_bomb_ms = 0;
                if !self.rules.unlimited_bombs {
                    self.total_bombs.set(self.total_bombs.get() - 1);
                }

                let (x, y) = self.get_center();

                // log(format!("angle: {}", self.angle));

                actions.push(Action::SpawnBomb(Bomb::new(
                    self.player_id,
                    *my_id,
                    x,
                    y,
                    self.angle,
                    self.speed / 100.0,
                )));
            }

            let java_x = self.java_x() / RESOLUTION;
            if (keys.space && self.rules.bail_out) || java_x > 20_000 || java_x < -20_000 {
                self.spawn_man_action(*self.team.get(), my_id, actions);
                self.mode.set(PlaneMode::Falling);
                actions.push(Action::RegisterKill(KillEvent::new(
                    self.player_id,
                    None,
                    KillMethod::Plane,
                )));
            }
        }
    }

    fn drain_fuel(&mut self) {
        if self.rules.unlimited_fuel {
            return;
        }
        // drain fuel
        if self.fuel_counter > 0 {
            self.fuel_counter -= 1;
        }

        if self.fuel_counter == 0 {
            if self.total_fuel == 0 {
                self.motor_on.set(false);
            } else {
                self.fuel_counter = 100;
                self.set_fuel(self.total_fuel - 1);
            }
        }
    }

    pub fn set_fuel(&mut self, fuel_amount: i32) -> () {
        self.total_fuel = fuel_amount;
        self.client_fuel
            .set(get_client_percentage(self.total_fuel, self.get_max_fuel()));
    }

    pub fn set_ammo(&mut self, ammo_amount: i32) -> () {
        self.total_ammo = ammo_amount;
        self.client_ammo
            .set(get_client_percentage(self.total_ammo, self.get_max_ammo()));
    }

    pub fn player_id(&self) -> PlayerId {
        self.player_id
    }

    pub fn health(&self) -> i32 {
        self.total_health
    }

    /**
     * Returns some pseudo-random value between -0.5 and +0.5
     */
    fn deterministic_rotation_value(&self) -> f64 {
        let x = *self.client_x.get();
        let y = *self.client_y.get();

        // Combine x and y into a single value, for example by using a hash-like approach
        let combined = (x as i32 * 31 + y as i32).wrapping_mul(12345);

        // Normalize the combined value to be between -0.5 and +0.5
        let normalized = (combined as f64) / i32::MAX as f64;
        normalized / 2.0
    }

    pub fn do_plane_collision(&mut self) -> bool {
        // only do this if we're in flying mode
        if let PlaneMode::Flying = self.mode.get() {
            self.set_mode(PlaneMode::Dodging);

            // calculate rotation factor
            // the original game uses Math.random()
            // But we want this game to be deterministic in order to have replays one day.
            // Old:
            // PhysicalModel.access$118(this.physicalModel, (Math.random() - 0.5D) * 0.7853981633974483D);
            // Math.random() - 0.5D * (PI / 4)
            let rotation_factor = self.deterministic_rotation_value() * (PI / 4.0);

            self.angle += rotation_factor;

            self.flipped.set(!self.flipped.get());
            self.set_health(self.health() - self.rules.collision_damage as i32);
            // TODO: add message for the player who took out this plane if health < 0
            return true;
        }
        false
    }

    pub fn subtract_health(&mut self, amount: i32) -> () {
        let new_health = self.total_health - amount;
        self.set_health(new_health);
    }

    pub fn set_health(&mut self, health_amount: i32) -> () {
        self.total_health = health_amount;

        if self.total_health <= 0 {
            self.total_health = 0;
            self.mode.set(PlaneMode::Falling);
        }

        self.client_health.set(get_client_percentage(
            self.total_health,
            self.get_max_health(),
        ));
    }

    fn spawn_man_action(&mut self, team: Team, my_id: &PlaneId, actions: &mut Vec<Action>) {
        let mut man = Man::with_rules(team, &self.rules);
        let bounds = self.get_collision_bounds();
        man.set_x(bounds.x as i32 * RESOLUTION);
        man.set_y(bounds.y as i32 * RESOLUTION);
        actions.push(Action::SpawnMan(
            man,
            Some(ControllingEntity::Plane(*my_id)),
        ));
    }

    pub fn set_client_x(&mut self, new_client_x: i16) -> () {
        self.x = new_client_x as i32 * RESOLUTION;
        self.client_x.set(new_client_x);
    }

    pub fn set_client_y(&mut self, new_client_y: i16) -> () {
        self.y = new_client_y as i32 * RESOLUTION;
        self.client_y.set(new_client_y);
    }

    pub fn set_angle(&mut self, new_angle_radians: f64) -> () {
        self.angle = new_angle_radians;
        self.direction.set(radians_to_direction(self.angle));
    }

    pub fn get_runway(&self) -> Option<RunwayId> {
        self.runway
    }

    pub fn get_team(&self) -> Team {
        *self.team.get()
    }

    pub fn set_runway(&mut self, runway: Option<RunwayId>) -> () {
        self.runway = runway;
    }

    pub fn is_facing_runway_correctly(&self, runway: &mut Runway) -> bool {
        let facing = runway.get_facing();
        (facing == Facing::Right && self.angle == PI)
            || (facing == Facing::Left
                && self.angle == 0.0
                && runway.reserve_for(RunwayReservation::Landing))
    }

    pub fn flipped(&self) -> bool {
        *self.flipped.get()
    }

    pub fn can_land_on_runway(&self, runway: &Runway) -> bool {
        let x = (self.java_x() / RESOLUTION) as i16;

        if *self.mode.get() == PlaneMode::Landing {
            return false;
        }

        if x <= runway.get_landable_x() {
            return false;
        }

        if x + self.get_width() >= runway.get_landable_x() + runway.get_landable_width() {
            return false;
        }

        if *self.motor_on.get() {
            return false;
        }

        if self.speed >= 250.0 + self.get_speed_modifier() {
            return false;
        }

        if !self.is_valid_landing_angle() {
            return false;
        }

        true
    }

    fn is_valid_landing_angle(&self) -> bool {
        if !*self.flipped.get() {
            return self.angle < 0.8975979010256552 || self.angle > 5.385587406153931;
        }
        self.angle < 4.039190554615448 && self.angle > 2.243994752564138
    }

    pub(crate) fn get_mode(&self) -> PlaneMode {
        *self.mode.get()
    }

    pub(crate) fn set_mode(&mut self, mode: PlaneMode) -> () {
        self.mode.set(mode);
    }

    fn half_canvas_width(&self) -> i32 {
        (self.get_rotateable_image().width() / 2) as i32
    }

    fn half_canvas_height(&self) -> i32 {
        (self.get_rotateable_image().height() / 2) as i32
    }

    fn java_x(&self) -> i32 {
        self.x - self.half_canvas_width() * RESOLUTION
    }

    fn java_y(&self) -> i32 {
        self.y - self.half_canvas_height() * RESOLUTION
    }

    pub(crate) fn get_center(&self) -> (i16, i16) {
        (
            (self.java_x() / RESOLUTION + self.half_canvas_width()) as i16,
            (self.java_y() / RESOLUTION + self.half_canvas_height()) as i16,
        )
    }

    fn bounds_for_image(&self, img: &RgbaImage) -> BoundingBox {
        BoundingBox {
            x: (self.java_x() / RESOLUTION) as i16,
            y: (self.java_y() / RESOLUTION) as i16,
            width: img.width() as i16,
            height: img.height() as i16,
        }
    }

    pub(crate) fn get_width(&self) -> i16 {
        self.rotated_image.width() as i16
    }

    pub fn get_motor_on(&self) -> bool {
        *self.motor_on.get()
    }

    pub(crate) fn get_client_x(&self) -> i16 {
        *self.client_x.get()
    }

    pub(crate) fn get_client_y(&self) -> i16 {
        *self.client_y.get()
    }

    pub(crate) fn get_bottom_height(&self) -> i16 {
        let image = self.get_image();
        let (width, height) = image.dimensions();

        let lowest_opaque_row = (0..height)
            .rev()
            .find(|&y| (0..width).any(|x| image.get_pixel(x, y)[3] >= 128))
            .map(|y| y + 1)
            .unwrap_or(0);

        let canvas = self.get_rotateable_image().height();
        let image_top_from_center = (canvas / 2) as i32 - ((canvas - height) / 2) as i32;

        (lowest_opaque_row as i32 - image_top_from_center) as i16
    }

    pub fn set_downed_by(&mut self, player_id: Option<PlayerId>) -> () {
        self.downed_by = player_id
    }

    pub fn inspect(&self, abandoned: bool, downed_by: Option<InspectOwner>) -> PlaneInspect {
        PlaneInspect {
            plane_type: *self.plane_type.get(),
            mode: *self.mode.get(),
            health: self.total_health,
            health_percent: (*self.client_health.get() as u32 * 100 / 255) as u8,
            ammo: self.total_ammo,
            ammo_percent: (*self.client_ammo.get() as u32 * 100 / 255) as u8,
            fuel_percent: (*self.client_fuel.get() as u32 * 100 / 255) as u8,
            bombs: *self.total_bombs.get(),
            motor_on: *self.motor_on.get(),
            flipped: *self.flipped.get(),
            speed: self.speed,
            direction: *self.direction.get(),
            abandoned,
            downed_by,
        }
    }

    pub fn get_downed_by(&self) -> Option<PlayerId> {
        self.downed_by
    }

    pub fn get_plane_type(&self) -> PlaneType {
        *self.plane_type.get()
    }

    pub(crate) fn get_speed(&self) -> f64 {
        self.speed
    }

    pub(crate) fn get_angle(&self) -> f64 {
        self.angle
    }

    pub(crate) fn get_ammo(&self) -> i32 {
        self.total_ammo
    }

    pub(crate) fn get_bombs(&self) -> u8 {
        *self.total_bombs.get()
    }

    pub(crate) fn get_fuel_ratio(&self) -> f64 {
        self.total_fuel as f64 / self.get_max_fuel() as f64
    }

    pub(crate) fn get_health_ratio(&self) -> f64 {
        self.total_health as f64 / self.get_max_health() as f64
    }

    pub(crate) fn get_bullet_speed(&self) -> f64 {
        ((self.speed / 100.0 + 4.0) * 25.0).min(200.0).floor() / 25.0
    }

    pub(crate) fn get_landing_speed_limit(&self) -> f64 {
        250.0 + self.get_speed_modifier()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ghost {
    pub state: FlightState,
    pub flipped: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct FlightState {
    pub x: i32,
    pub y: i32,
    pub angle: f64,
    pub speed: f64,
}

#[derive(Clone, Copy)]
pub(crate) struct FlightModel {
    gravity: f64,
    gravity_pull: f64,
    min_resistance: f64,
    speed_modifier: f64,
    acceleration: f64,
    max_y: i16,
    turn_step: f64,
    half_canvas_height: i32,
}

impl FlightModel {
    pub(crate) fn run(&self, s: &mut FlightState) {
        self.gravity(s);
        self.air_resistance(s);
    }

    pub(crate) fn accelerate(&self, s: &mut FlightState) {
        s.speed += self.acceleration * self.height_multiplier(s);
    }

    pub(crate) fn steer_up(&self, s: &mut FlightState) {
        s.angle += s.speed / 100.0 / 4.0 * self.turn_step;
        if s.angle >= 2.0 * PI {
            s.angle -= 2.0 * PI;
        }
    }

    pub(crate) fn steer_down(&self, s: &mut FlightState) {
        s.angle -= s.speed / 100.0 / 4.0 * self.turn_step;
        if s.angle < 0.0 {
            s.angle += 2.0 * PI;
        }
    }

    pub(crate) fn advance(&self, s: &mut FlightState) {
        s.x += (100.0 * s.angle.cos() * s.speed / 100.0) as i32;
        s.y += (100.0 * s.angle.sin() * s.speed / 100.0) as i32;
    }

    pub(crate) fn in_motor_bounds(&self, s: &FlightState, half_canvas_width: i32) -> bool {
        let java_x = (s.x - half_canvas_width * RESOLUTION) / RESOLUTION;
        java_x < 20_000 && java_x > -20_000
    }

    fn air_resistance(&self, s: &mut FlightState) {
        let mut resistance = (s.speed - self.speed_modifier).powi(2) * 5.0e-5;
        if resistance < self.min_resistance {
            resistance = self.min_resistance;
        }
        s.speed -= resistance;
        if s.speed < 0.0 {
            s.speed = 0.0;
        }
    }

    fn gravity(&self, s: &mut FlightState) {
        let mut d1 = (1.0 - s.speed / 150.0) * self.gravity_pull;
        if d1 < 0.0 {
            d1 = 0.0;
        }

        if (s.angle >= PI / 2.0) && (s.angle <= 3.0 * PI / 2.0) {
            d1 = -d1;
        }

        s.angle += d1;
        if s.angle < 0.0 {
            s.angle += 2.0 * PI;
        } else if s.angle >= 2.0 * PI {
            s.angle -= 2.0 * PI;
        }

        let d2 = self.gravity * s.angle.sin();
        s.speed += d2;
        if s.speed < 0.0 {
            s.speed = 0.0;
        }
    }

    fn height_multiplier(&self, s: &FlightState) -> f64 {
        let java_y = s.y - self.half_canvas_height * RESOLUTION;
        let mut multiplier = ((java_y / RESOLUTION) as i16 - (MAX_Y + self.max_y)) as f64 / 150.0;
        if multiplier > 1.0 {
            multiplier = 1.0;
        }
        multiplier
    }
}

impl Plane {
    pub(crate) fn flight_model(&self) -> FlightModel {
        FlightModel {
            gravity: self.gravity,
            gravity_pull: self.gravity_pull,
            min_resistance: self.air_resistance,
            speed_modifier: self.get_speed_modifier(),
            acceleration: self.get_acceleration_speed(),
            max_y: self.get_max_y(),
            turn_step: self.get_turn_step(),
            half_canvas_height: self.half_canvas_height(),
        }
    }

    pub(crate) fn flight_state(&self) -> FlightState {
        FlightState {
            x: self.x,
            y: self.y,
            angle: self.angle,
            speed: self.speed,
        }
    }

    pub(crate) fn bullet_spawn(&self, s: &FlightState) -> (i16, i16) {
        let half_w = self.half_canvas_width();
        let half_h = self.half_canvas_height();
        let java_x = s.x - half_w * RESOLUTION;
        let java_y = s.y - half_h * RESOLUTION;
        let x = ((java_x + half_w * RESOLUTION) as f64
            + s.angle.cos() * (half_w + 2) as f64 * 100.0) as i32
            / RESOLUTION;
        let y = ((java_y + half_h * RESOLUTION) as f64
            + s.angle.sin() * (half_h + 2) as f64 * 100.0) as i32
            / RESOLUTION;
        (x as i16, y as i16)
    }

    pub(crate) fn center_of(&self, s: &FlightState) -> (i16, i16) {
        let half_w = self.half_canvas_width();
        let half_h = self.half_canvas_height();
        (
            ((s.x - half_w * RESOLUTION) / RESOLUTION + half_w) as i16,
            ((s.y - half_h * RESOLUTION) / RESOLUTION + half_h) as i16,
        )
    }

    pub(crate) fn ghost_bounds(&self, g: &Ghost) -> BoundingBox {
        let img = self.get_rotateable_image();
        BoundingBox {
            x: ((g.state.x - self.half_canvas_width() * RESOLUTION) / RESOLUTION) as i16,
            y: ((g.state.y - self.half_canvas_height() * RESOLUTION) / RESOLUTION) as i16,
            width: img.width() as i16,
            height: img.height() as i16,
        }
    }

    pub(crate) fn ghost_mask(&self, g: &Ghost) -> RgbaImage {
        rotate_image(
            self.get_rotateable_image(),
            direction_to_radians(radians_to_direction(g.state.angle)),
            g.flipped,
        )
    }

    pub(crate) fn predict(&self, keys: Option<&PlayerKeyboard>, ticks: usize) -> Vec<Ghost> {
        let model = self.flight_model();
        let half_w = self.half_canvas_width();
        let mut s = self.flight_state();
        let mut mode = *self.mode.get();
        let mut flipped = *self.flipped.get();
        let mut motor = *self.motor_on.get();
        let mut last_flip = self.last_flip_ms;
        let mut last_motor = self.last_motor_on_ms;
        let mut dodge = self.dodge_counter;
        let mut path = Vec::with_capacity(ticks);

        for _ in 0..ticks {
            last_flip = last_flip.saturating_add(10);
            last_motor = last_motor.saturating_add(10);
            match mode {
                PlaneMode::Flying => {
                    if let Some(k) = keys {
                        if k.up && last_flip > self.flip_delay_ms {
                            flipped = !flipped;
                            last_flip = 0;
                        }
                        if k.right {
                            model.steer_up(&mut s);
                        }
                        if k.left {
                            model.steer_down(&mut s);
                        }
                        if k.down && last_motor > self.motor_on_delay_ms && self.fuel_counter > 0 {
                            motor = !motor;
                            last_motor = 0;
                        }
                    }
                    if motor && model.in_motor_bounds(&s, half_w) {
                        model.accelerate(&mut s);
                    }
                    model.run(&mut s);
                    if s.speed != 0.0 {
                        model.advance(&mut s);
                    }
                }
                PlaneMode::Dodging => {
                    if motor {
                        model.accelerate(&mut s);
                    }
                    model.run(&mut s);
                    model.advance(&mut s);
                    dodge += 1;
                    if dodge > 40 {
                        mode = PlaneMode::Flying;
                        dodge = 0;
                    } else if dodge == 10 || dodge == 20 || dodge == 30 {
                        flipped = !flipped;
                    }
                }
                PlaneMode::Falling => {
                    model.run(&mut s);
                    model.advance(&mut s);
                }
                _ => {}
            }
            path.push(Ghost { state: s, flipped });
        }
        path
    }

    fn with_flight(&mut self, f: impl FnOnce(&FlightModel, &mut FlightState)) {
        let model = self.flight_model();
        let mut state = self.flight_state();
        f(&model, &mut state);
        self.x = state.x;
        self.y = state.y;
        self.angle = state.angle;
        self.speed = state.speed;
    }

    fn run(&mut self) {
        self.with_flight(|m, s| m.run(s));
    }

    fn accelerate(&mut self) {
        self.with_flight(|m, s| m.accelerate(s));
    }

    fn steer_up(&mut self) {
        self.with_flight(|m, s| m.steer_up(s));
    }

    fn steer_down(&mut self) {
        self.with_flight(|m, s| m.steer_down(s));
    }
}

impl Plane {
    fn get_max_ammo(&self) -> i32 {
        self.plane_rules().ammo as i32
    }

    fn get_max_bombs(&self) -> u8 {
        self.plane_rules().bombs
    }

    fn get_max_fuel(&self) -> i32 {
        self.plane_rules().fuel as i32
    }

    fn get_max_health(&self) -> i32 {
        self.plane_rules().health as i32
    }

    fn plane_rules(&self) -> &crate::rules::PlaneRules {
        self.rules.plane(*self.plane_type.get())
    }

    pub(crate) fn carries_bombs(&self) -> bool {
        self.rules.bombs && self.get_max_bombs() > 0
    }

    fn get_acceleration_speed(&self) -> f64 {
        self.plane_rules().acceleration
    }

    fn get_max_y(&self) -> i16 {
        match self.plane_type.get() {
            PlaneType::Albatros => -50,
            PlaneType::Junkers => 10,
            PlaneType::Fokker => 0,
            PlaneType::Bristol => -20,
            PlaneType::Salmson => -140,
            PlaneType::Sopwith => 20,
        }
    }

    pub(crate) fn get_turn_step(&self) -> f64 {
        self.plane_rules().turn_step
    }

    fn get_shoot_delay(&self) -> i32 {
        self.plane_rules().shoot_delay_ms as i32
    }

    fn get_speed_modifier(&self) -> f64 {
        self.plane_rules().speed_bonus as f64
    }

    fn get_rotateable_image(&self) -> &RgbaImage {
        match self.plane_type.get() {
            PlaneType::Albatros => &self.image_albatros_rotateable,
            PlaneType::Junkers => &self.image_junkers_rotateable,
            PlaneType::Fokker => &self.image_fokker_rotateable,
            PlaneType::Bristol => &self.image_bristol_rotateable,
            PlaneType::Salmson => &self.image_salmson_rotateable,
            PlaneType::Sopwith => &self.image_sopwith_rotateable,
        }
    }

    fn rotated_collision_image(&self) -> RgbaImage {
        rotate_image(
            self.get_rotateable_image(),
            direction_to_radians(*self.direction.get()),
            self.flipped(),
        )
    }

    fn rotateable_image_for(plane_type: PlaneType) -> SharedImage {
        shared_rotateable_image(match plane_type {
            PlaneType::Albatros => PLANE4,
            PlaneType::Junkers => PLANE5,
            PlaneType::Fokker => PLANE6,
            PlaneType::Bristol => PLANE7,
            PlaneType::Salmson => PLANE8,
            PlaneType::Sopwith => PLANE9,
        })
    }

    pub(crate) fn release_rotated_image(&mut self) {
        if let Some((plane_type, _, _)) = self.rotated_key {
            self.rotated_image = Self::rotateable_image_for(plane_type);
        }
    }

    pub(crate) fn rebuild_rotated_image(&mut self) {
        if let Some((plane_type, direction, flipped)) = self.rotated_key {
            self.rotated_image = SharedImage::new(rotate_image(
                &Self::rotateable_image_for(plane_type),
                direction_to_radians(direction),
                flipped,
            ));
        }
    }

    fn get_image(&self) -> &RgbaImage {
        match self.plane_type.get() {
            PlaneType::Albatros => &self.image_albatros,
            PlaneType::Junkers => &self.image_junkers,
            PlaneType::Fokker => &self.image_fokker,
            PlaneType::Bristol => &self.image_bristol,
            PlaneType::Salmson => &self.image_salmson,
            PlaneType::Sopwith => &self.image_sopwith,
        }
    }
}

impl Entity for Plane {
    fn get_type(&self) -> EntityType {
        EntityType::Plane
    }
}

impl SolidEntity for Plane {
    fn get_collision_bounds(&self) -> BoundingBox {
        self.bounds_for_image(self.get_collision_image().unwrap())
    }

    fn debug_shape(&self) -> (BoundingBox, Option<Cow<'_, RgbaImage>>) {
        let img = self.rotated_collision_image();
        (self.bounds_for_image(&img), Some(Cow::Owned(img)))
    }

    fn get_collision_image(&self) -> Option<&RgbaImage> {
        Some(&self.rotated_image)
    }

    fn do_rotate_collision_image(&mut self) -> () {
        let key = (
            *self.plane_type.get(),
            *self.direction.get(),
            self.flipped(),
        );
        if self.rotated_key == Some(key) {
            return;
        }
        self.rotated_image = SharedImage::new(self.rotated_collision_image());
        self.rotated_key = Some(key);
    }

    fn is_alive(&self) -> bool {
        true
    }
}
