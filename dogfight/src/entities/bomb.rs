use crate::inspect::BombInspect;
use dogfight_macros::Networked;
use image::RgbaImage;
use std::borrow::Cow;

use crate::{
    collision::{BoundingBox, SolidEntity},
    images::{rotate_image, shared_rotateable_image, SharedImage, BOMB},
    math::{direction_to_radians, radians_to_direction},
    network::{property::Property, EntityProperties, NetworkedEntity},
    world::RESOLUTION,
};

use super::{
    container::{PlaneId, PlayerId},
    entity::Entity,
    types::EntityType,
};

#[derive(Networked, Clone)]
pub struct Bomb {
    player_id: PlayerId,
    origin: PlaneId,
    x: i32,
    y: i32,
    #[delta]
    client_x: Property<i16>,
    #[delta]
    client_y: Property<i16>,
    direction: Property<u8>,
    angle: f64,
    x_speed: f64,
    y_speed: f64,
    image: SharedImage,
    rotated_image: SharedImage,
    is_alive: bool,
}

impl Bomb {
    pub fn new(
        player_id: PlayerId,
        origin: PlaneId,
        x: i16,
        y: i16,
        angle: f64,
        speed: f64,
    ) -> Bomb {
        let dir = radians_to_direction(angle);
        let angle = direction_to_radians(dir);
        Bomb {
            player_id,
            origin,
            x: (x as i32) * RESOLUTION,
            y: (y as i32) * RESOLUTION,
            client_x: Property::new(x),
            client_y: Property::new(y),
            direction: Property::new(dir),
            angle: angle,
            x_speed: angle.cos() * speed * 100.0,
            y_speed: angle.sin() * speed * 100.0,

            image: shared_rotateable_image(BOMB),
            rotated_image: shared_rotateable_image(BOMB),
            is_alive: true,
        }
    }

    pub fn get_origin(&self) -> PlaneId {
        self.origin
    }

    pub fn kill(&mut self) -> () {
        self.is_alive = false;
    }

    pub fn inspect(&self) -> BombInspect {
        BombInspect {
            speed: (self.x_speed * self.x_speed + self.y_speed * self.y_speed).sqrt(),
            direction: *self.direction.get(),
        }
    }

    pub fn player_id(&self) -> PlayerId {
        self.player_id
    }

    pub fn set_position(&mut self, x: i16, y: i16) {
        self.x = x as i32 * RESOLUTION;
        self.y = y as i32 * RESOLUTION;
        self.client_x.set(x);
        self.client_y.set(y);
    }

    pub fn is_out_of_bounds(&self) -> bool {
        self.y > 80_000
    }

    pub fn tick(&mut self) {
        bomb_step(
            &mut self.x,
            &mut self.y,
            &mut self.x_speed,
            &mut self.y_speed,
        );

        self.client_x.set((self.x / RESOLUTION) as i16);
        self.client_y.set((self.y / RESOLUTION) as i16);

        // update angle/direction
        self.angle = self.y_speed.atan2(self.x_speed);
        self.direction.set(radians_to_direction(self.angle));
    }

    pub fn get_x(&self) -> i16 {
        *self.client_x.get()
    }

    pub fn get_y(&self) -> i16 {
        *self.client_y.get()
    }
}

impl Entity for Bomb {
    fn get_type(&self) -> EntityType {
        EntityType::Bomb
    }
}

impl SolidEntity for Bomb {
    fn get_collision_bounds(&self) -> BoundingBox {
        BoundingBox {
            x: (self.x / RESOLUTION) as i16,
            y: (self.y / RESOLUTION) as i16,
            width: self.image.width() as i16,
            height: self.image.height() as i16,
        }
    }

    fn get_collision_image(&self) -> Option<&RgbaImage> {
        Some(&self.rotated_image)
    }

    fn do_rotate_collision_image(&mut self) -> () {
        self.rotated_image = SharedImage::new(rotate_image(&self.image, self.angle, false));
    }

    fn debug_shape(&self) -> (BoundingBox, Option<Cow<'_, RgbaImage>>) {
        (
            self.get_collision_bounds(),
            Some(Cow::Owned(rotate_image(&self.image, self.angle, false))),
        )
    }

    fn is_alive(&self) -> bool {
        self.is_alive
    }
}

fn bomb_step(x: &mut i32, y: &mut i32, x_speed: &mut f64, y_speed: &mut f64) {
    *x += ((RESOLUTION as f64) * *x_speed / (RESOLUTION as f64)) as i32;
    *y += ((RESOLUTION as f64) * *y_speed / (RESOLUTION as f64)) as i32;
    *x_speed -= *x_speed * 0.01;
    *y_speed += 3.3333333333333335;
}

pub(crate) fn bomb_path(x: i16, y: i16, angle: f64, speed: f64, ticks: usize) -> Vec<(i16, i16)> {
    let angle = direction_to_radians(radians_to_direction(angle));
    let mut bx = x as i32 * RESOLUTION;
    let mut by = y as i32 * RESOLUTION;
    let mut x_speed = angle.cos() * speed * 100.0;
    let mut y_speed = angle.sin() * speed * 100.0;
    (0..ticks)
        .map(|_| {
            bomb_step(&mut bx, &mut by, &mut x_speed, &mut y_speed);
            ((bx / RESOLUTION) as i16, (by / RESOLUTION) as i16)
        })
        .collect()
}
