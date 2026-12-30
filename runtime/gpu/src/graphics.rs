//! Minimal 3D math and Entity-Component-System (ECS) foundation for CXW graphics/game engines.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Vec3 {
    pub const fn new(x: f64, y: f64, z: f64) -> Self {
        Self { x, y, z }
    }

    pub fn add(self, other: Vec3) -> Vec3 {
        Vec3::new(self.x + other.x, self.y + other.y, self.z + other.z)
    }

    pub fn scale(self, s: f64) -> Vec3 {
        Vec3::new(self.x * s, self.y * s, self.z * s)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EntityId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub pos: Vec3,
    pub vel: Vec3,
}

/// Deterministic Entity-Component-System world foundation.
#[derive(Debug, Default)]
pub struct EcsWorld {
    next_id: u64,
    pub transforms: Vec<(EntityId, Transform)>,
}

impl EcsWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn spawn(&mut self, pos: Vec3, vel: Vec3) -> EntityId {
        let id = EntityId(self.next_id);
        self.next_id += 1;
        self.transforms.push((id, Transform { pos, vel }));
        id
    }

    pub fn step_physics(&mut self, dt: f64) {
        for (_, tf) in &mut self.transforms {
            tf.pos = tf.pos.add(tf.vel.scale(dt));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ecs_steps_entity_transforms_deterministically() {
        let mut world = EcsWorld::new();
        world.spawn(Vec3::new(0.0, 1.0, 0.0), Vec3::new(2.0, 0.0, -3.0));
        world.step_physics(0.5);
        assert_eq!(world.transforms[0].1.pos, Vec3::new(1.0, 1.0, -1.5));
    }
}
