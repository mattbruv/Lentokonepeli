use dogfight_macros::Networked;
use image::RgbaImage;

use crate::{
    collision::{BoundingBox, SolidEntity},
    images::{get_image, shared_image, SharedImage, BEACH_L, BEACH_L_DESERT},
    network::{property::*, EntityProperties, NetworkedEntity},
};

use super::{
    entity::Entity,
    types::{EntityType, Facing, Terrain},
};

#[derive(Networked, Clone)]
pub struct Coast {
    terrain: Property<Terrain>,
    facing: Property<Facing>,
    client_x: Property<i16>,
    client_y: Property<i16>,

    image_normal: SharedImage,
    image_desert: SharedImage,
    image_normal_flipped: SharedImage,
    image_desert_flipped: SharedImage,
}

impl Coast {
    pub fn new(terrain: Terrain, facing: Facing, x: i16, y: i16) -> Self {
        Coast {
            terrain: Property::new(terrain),
            facing: Property::new(facing),
            client_x: Property::new(x),
            client_y: Property::new(y),
            image_normal: shared_image(BEACH_L),
            image_desert: shared_image(BEACH_L_DESERT),
            image_normal_flipped: SharedImage::new(mirror_into_width(
                &get_image(BEACH_L),
                get_image(BEACH_L).width(),
            )),
            image_desert_flipped: SharedImage::new(mirror_into_width(
                &get_image(BEACH_L_DESERT),
                get_image(BEACH_L).width(),
            )),
        }
    }
}

fn mirror_into_width(source: &RgbaImage, width: u32) -> RgbaImage {
    let mut mirrored = RgbaImage::new(width, source.height());
    for (x, y, pixel) in mirrored.enumerate_pixels_mut() {
        let source_x = width as i64 - 1 - x as i64;
        if source_x >= 0 && source_x < source.width() as i64 {
            *pixel = *source.get_pixel(source_x as u32, y);
        }
    }
    mirrored
}

impl Entity for Coast {
    fn get_type(&self) -> EntityType {
        EntityType::Coast
    }
}

impl SolidEntity for Coast {
    fn get_collision_bounds(&self) -> BoundingBox {
        let img = self.get_collision_image().unwrap();
        BoundingBox {
            x: *self.client_x.get(),
            y: *self.client_y.get(),
            width: img.width() as i16,
            height: img.height() as i16,
        }
    }

    fn get_collision_image(&self) -> Option<&RgbaImage> {
        match self.facing.get() {
            Facing::Left => match self.terrain.get() {
                Terrain::Normal => Some(&self.image_normal),
                Terrain::Desert => Some(&self.image_desert),
            },
            Facing::Right => match self.terrain.get() {
                Terrain::Normal => Some(&self.image_normal_flipped),
                Terrain::Desert => Some(&self.image_desert_flipped),
            },
        }
    }

    fn do_rotate_collision_image(&mut self) -> () {}

    fn is_alive(&self) -> bool {
        true
    }
}
