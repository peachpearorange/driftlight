//! Skeletal animation for rigid parts.
//!
//! Each hull rides exactly one bone (rigid skinning — natural for convex
//! pieces). A `Pose` is per-bone local rotation + offset; animations are
//! pure functions `time -> Pose` defined next to the creature models.

use super::model::Bone;
use glam::{Mat4, Quat, Vec3};

#[derive(Clone, Debug)]
pub struct Pose {
    pub rot: Vec<Quat>,
    pub offset: Vec<Vec3>,
}

impl Pose {
    pub fn rest(n: usize) -> Pose {
        Pose { rot: vec![Quat::IDENTITY; n], offset: vec![Vec3::ZERO; n] }
    }

    pub fn rotate(mut self, bone: usize, q: Quat) -> Pose {
        if bone < self.rot.len() {
            self.rot[bone] = q * self.rot[bone];
        }
        self
    }

    pub fn shift(mut self, bone: usize, v: Vec3) -> Pose {
        if bone < self.offset.len() {
            self.offset[bone] += v;
        }
        self
    }
}

// DECISION rigid-skinning [deliberate]: Each convex part rides exactly one bone; a pose is a rotation and offset per bone, folded parent-first.
//   why: rigid skinning suits convex pieces, and there are no vertex weights to author.
/// Skinning matrices: model-space rest → model-space posed, per bone.
/// Bones are ordered parent-first, so a single left fold suffices.
pub fn skin(bones: &[Bone], pose: &Pose) -> Vec<Mat4> {
    let world: Vec<Mat4> = bones.iter().enumerate().fold(Vec::with_capacity(bones.len()), |mut acc, (i, b)| {
        let (parent_world, parent_pivot) = b.parent.map_or((Mat4::IDENTITY, Vec3::ZERO), |p| (acc[p as usize], bones[p as usize].pivot));
        let local = Mat4::from_translation(b.pivot - parent_pivot + pose.offset.get(i).copied().unwrap_or_default())
            * Mat4::from_quat(pose.rot.get(i).copied().unwrap_or_default());
        acc.push(parent_world * local);
        acc
    });
    world.iter().zip(bones).map(|(w, b)| *w * Mat4::from_translation(-b.pivot)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rest_pose_is_identity() {
        let bones = [Bone { parent: None, pivot: Vec3::ZERO }, Bone { parent: Some(0), pivot: Vec3::new(1.0, 2.0, 3.0) }];
        for m in skin(&bones, &Pose::rest(2)) {
            assert!(m.abs_diff_eq(Mat4::IDENTITY, 1e-5));
        }
    }

    #[test]
    fn child_rotates_about_its_pivot_and_inherits_parent() {
        let bones = [Bone { parent: None, pivot: Vec3::ZERO }, Bone { parent: Some(0), pivot: Vec3::X }];
        let pose = Pose::rest(2).rotate(1, Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
        let m = skin(&bones, &pose)[1];
        // A point one unit beyond the pivot swings up around it.
        assert!(m.transform_point3(Vec3::new(2.0, 0.0, 0.0)).abs_diff_eq(Vec3::new(1.0, 1.0, 0.0), 1e-5));
        assert!(m.transform_point3(Vec3::X).abs_diff_eq(Vec3::X, 1e-5));
    }
}
