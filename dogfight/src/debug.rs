use std::borrow::Cow;

use image::RgbaImage;
use serde::Serialize;
use ts_rs::TS;

use crate::{
    collision::{BoundingBox, DebugEntity, DebugEntityType, SolidEntity},
    entities::{
        bomb::Bomb, bullet::Bullet, bunker::Bunker, explosion::Explosion, man::Man, plane::Plane,
        player::ControllingEntity, runway::Runway,
    },
    math::Point,
    tick_actions::{Action, RemoveData},
    world::World,
};

#[derive(Debug, Clone, Serialize, TS)]
#[ts(export)]
pub struct CollisionHit {
    pub entity: DebugEntity,
    pub contacts: Vec<Point>,
    pub removed: bool,
}

struct CollisionShape<'a> {
    ent_type: DebugEntityType,
    bounds: BoundingBox,
    image: Option<Cow<'a, RgbaImage>>,
}

impl CollisionShape<'_> {
    fn filled(&self, x: i16, y: i16) -> bool {
        match &self.image {
            None => true,
            Some(img) => img
                .get_pixel_checked((x - self.bounds.x) as u32, (y - self.bounds.y) as u32)
                .is_some_and(|p| p.0[3] != 0),
        }
    }

    fn contacts(&self, other: &CollisionShape) -> Vec<Point> {
        let Some(area) = self.bounds.intersection(&other.bounds) else {
            return vec![];
        };
        let mut points = vec![];
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if self.filled(x, y) && other.filled(x, y) {
                    points.push(Point {
                        x: x as i32,
                        y: y as i32,
                    });
                }
            }
        }
        points
    }
}

macro_rules! collect_shapes {
    ($shapes:ident, $world:ident, $($field:ident => $variant:ident),*) => {
        $(
            for (idx, entity) in $world.$field.get_map() {
                let (bounds, image) = entity.debug_shape();
                $shapes.push(CollisionShape {
                    ent_type: DebugEntityType::$variant(*idx),
                    bounds,
                    image,
                });
            }
        )*
    };
}

macro_rules! collect_debug {
    ($world:ident, $field:ident, $variant:ident, $team:expr) => {
        $world
            .$field
            .get_map()
            .iter()
            .filter(|(_, entity)| {
                let bounds = entity.get_collision_bounds();
                bounds.width > 0 && bounds.height > 0
            })
            .map(|(idx, entity)| {
                let (bounding_box, pixels) = entity.get_debug_shape();
                DebugEntity {
                    ent_type: DebugEntityType::$variant(*idx),
                    bounding_box,
                    pixels,
                    team: $team(entity),
                    abandoned: false,
                }
            })
            .collect::<Vec<DebugEntity>>()
    };
}

impl World {
    pub fn debug(&self, terrain: bool, dynamic: bool) -> String {
        serde_json::to_string(&self.debug_entities(terrain, dynamic)).unwrap()
    }

    pub fn collision_hits_json(&self) -> String {
        serde_json::to_string(&self.collision_hits).unwrap()
    }

    pub(crate) fn health_snapshot(&self) -> Vec<(DebugEntityType, i32)> {
        if !self.record_collision_hits {
            return vec![];
        }
        let planes = self
            .planes
            .get_map()
            .iter()
            .map(|(id, plane)| (DebugEntityType::Plane(*id), plane.health()));
        let runways = self
            .runways
            .get_map()
            .iter()
            .map(|(id, runway)| (DebugEntityType::Runway(*id), runway.health()));
        let bunkers = self
            .bunkers
            .get_map()
            .iter()
            .map(|(id, bunker)| (DebugEntityType::Bunker(*id), bunker.health()));
        planes.chain(runways).chain(bunkers).collect()
    }

    fn current_health(&self, ent_type: DebugEntityType) -> Option<i32> {
        match ent_type {
            DebugEntityType::Plane(id) => self.planes.get(id).map(|p| p.health()),
            DebugEntityType::Runway(id) => self.runways.get(id).map(|r| r.health()),
            DebugEntityType::Bunker(id) => self.bunkers.get(id).map(|b| b.health()),
            _ => None,
        }
    }

    pub(crate) fn record_collision_hits(
        &mut self,
        actions: &[Action],
        health_before: &[(DebugEntityType, i32)],
    ) {
        if !self.record_collision_hits {
            return;
        }
        let mut hits: Vec<(DebugEntityType, bool)> = vec![];
        for action in actions {
            let Action::RemoveEntity(remove) = action else {
                continue;
            };
            let ent_type = match remove {
                RemoveData::Man(id) => DebugEntityType::Man(*id),
                RemoveData::Plane(id) => DebugEntityType::Plane(*id),
                RemoveData::Bomb(id) => DebugEntityType::Bomb(*id),
                RemoveData::Explosion(id) => DebugEntityType::Explosion(*id),
                RemoveData::Bullet(id) => DebugEntityType::Bullet(*id),
            };
            if !hits.iter().any(|(hit, _)| *hit == ent_type) {
                hits.push((ent_type, true));
            }
        }
        for (ent_type, before) in health_before {
            if self
                .current_health(*ent_type)
                .is_some_and(|now| now < *before)
                && !hits.iter().any(|(hit, _)| hit == ent_type)
            {
                hits.push((*ent_type, false));
            }
        }
        if hits.is_empty() {
            return;
        }

        let mut shapes: Vec<CollisionShape> = vec![];
        collect_shapes!(
            shapes, self,
            men => Man, planes => Plane, bullets => Bullet, bombs => Bomb,
            explosions => Explosion, runways => Runway, bunkers => Bunker,
            grounds => Ground, coasts => Coast, waters => Water
        );
        let entities = self.debug_entities(true, true);

        let mut records = vec![];
        for (ent_type, removed) in hits {
            let Some(shape) = shapes.iter().find(|s| s.ent_type == ent_type) else {
                continue;
            };
            let contacts: Vec<Point> = shapes
                .iter()
                .filter(|other| other.ent_type != ent_type)
                .flat_map(|other| shape.contacts(other))
                .collect();
            if contacts.is_empty() {
                continue;
            }
            if let Some(entity) = entities.iter().find(|e| e.ent_type == ent_type) {
                records.push(CollisionHit {
                    entity: entity.clone(),
                    contacts,
                    removed,
                });
            }
        }
        self.collision_hits.extend(records);
    }

    fn debug_entities(&self, terrain: bool, dynamic: bool) -> Vec<DebugEntity> {
        let mut debug_info: Vec<DebugEntity> = vec![];
        let players = &self.players;

        if dynamic {
            debug_info.extend(collect_debug!(self, men, Man, |man: &Man| {
                Some(man.get_team())
            }));
        }

        if terrain {
            debug_info.extend(collect_debug!(self, grounds, Ground, |_| None));
            debug_info.extend(collect_debug!(self, waters, Water, |_| None));
        }

        if dynamic {
            let mut planes =
                collect_debug!(self, planes, Plane, |plane: &Plane| Some(plane.get_team()));
            for entry in planes.iter_mut() {
                if let DebugEntityType::Plane(id) = entry.ent_type {
                    entry.abandoned = !players
                        .get_map()
                        .values()
                        .any(|p| p.get_controlling() == Some(ControllingEntity::Plane(id)));
                }
            }
            debug_info.extend(planes);
        }

        if terrain {
            debug_info.extend(collect_debug!(self, coasts, Coast, |_| None));
            debug_info.extend(collect_debug!(self, runways, Runway, |runway: &Runway| {
                Some(*runway.get_team())
            }));
            debug_info.extend(collect_debug!(self, bunkers, Bunker, |bunker: &Bunker| {
                Some(*bunker.get_team())
            }));
            debug_info.extend(
                self.runways
                    .get_map()
                    .iter()
                    .map(|(idx, runway)| DebugEntity {
                        ent_type: DebugEntityType::Runway(*idx),
                        bounding_box: runway.get_landing_bounds(),
                        pixels: None,
                        team: Some(*runway.get_team()),
                        abandoned: false,
                    }),
            );
        }

        if dynamic {
            debug_info.extend(collect_debug!(self, bombs, Bomb, |bomb: &Bomb| players
                .get(bomb.player_id())
                .and_then(|p| *p.get_team())));
            debug_info.extend(collect_debug!(
                self,
                explosions,
                Explosion,
                |explosion: &Explosion| *explosion.get_team()
            ));
            debug_info.extend(collect_debug!(self, bullets, Bullet, |bullet: &Bullet| {
                players.get(bullet.player_id()).and_then(|p| *p.get_team())
            }));
        }

        debug_info
    }
}

pub fn log(message: String) -> () {
    #[cfg(target_arch = "wasm32")]
    web_sys::console::log_1(&format!("{}", message).into());
    #[cfg(not(target_arch = "wasm32"))]
    let _ = message;
}
