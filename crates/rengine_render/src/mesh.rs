//! CPU mesh data and its GPU counterpart. Vertex: position + normal + UV.

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
}

impl Vertex {
    pub const fn new(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position,
            normal,
            uv,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub name: String,
}

impl Mesh {
    pub fn new(vertices: Vec<Vertex>, indices: Vec<u32>, name: impl Into<String>) -> Self {
        Self {
            vertices,
            indices,
            name: name.into(),
        }
    }

    /// Unit cube centered at origin, flat normals, UV per face.
    pub fn cube() -> Self {
        let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
            (
                [0.0, 0.0, 1.0],
                [
                    [-0.5, -0.5, 0.5],
                    [0.5, -0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                ],
            ),
            (
                [0.0, 0.0, -1.0],
                [
                    [0.5, -0.5, -0.5],
                    [-0.5, -0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                    [0.5, 0.5, -0.5],
                ],
            ),
            (
                [-1.0, 0.0, 0.0],
                [
                    [-0.5, -0.5, -0.5],
                    [-0.5, -0.5, 0.5],
                    [-0.5, 0.5, 0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [1.0, 0.0, 0.0],
                [
                    [0.5, -0.5, 0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, 0.5, -0.5],
                    [0.5, 0.5, 0.5],
                ],
            ),
            (
                [0.0, 1.0, 0.0],
                [
                    [-0.5, 0.5, 0.5],
                    [0.5, 0.5, 0.5],
                    [0.5, 0.5, -0.5],
                    [-0.5, 0.5, -0.5],
                ],
            ),
            (
                [0.0, -1.0, 0.0],
                [
                    [-0.5, -0.5, -0.5],
                    [0.5, -0.5, -0.5],
                    [0.5, -0.5, 0.5],
                    [-0.5, -0.5, 0.5],
                ],
            ),
        ];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        let mut vertices = Vec::with_capacity(24);
        let mut indices = Vec::with_capacity(36);
        for (normal, face) in faces {
            let base = vertices.len() as u32;
            for (position, uv) in face.into_iter().zip(uvs) {
                vertices.push(Vertex::new(position, normal, uv));
            }
            indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        Self::new(vertices, indices, "cube")
    }

    /// Ground plane of size `size` on XZ, normal +Y.
    pub fn plane(size: f32) -> Self {
        let h = size * 0.5;
        Self::new(
            vec![
                Vertex::new([-h, 0.0, h], [0.0, 1.0, 0.0], [0.0, 0.0]),
                Vertex::new([h, 0.0, h], [0.0, 1.0, 0.0], [1.0, 0.0]),
                Vertex::new([h, 0.0, -h], [0.0, 1.0, 0.0], [1.0, 1.0]),
                Vertex::new([-h, 0.0, -h], [0.0, 1.0, 0.0], [0.0, 1.0]),
            ],
            vec![0, 1, 2, 0, 2, 3],
            "plane",
        )
    }
}

/// Procedural geometry for the editor's 3D transform gizmos.
pub mod gizmo {
    use super::{Mesh, Vertex};
    use rengine_core::Vec3;

    fn basis(axis: usize) -> (Vec3, Vec3, Vec3) {
        match axis {
            0 => (
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, 0.0),
            ),
            1 => (
                Vec3::new(0.0, 0.0, 1.0),
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ),
            _ => (
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ),
        }
    }

    fn push_triangle(
        vertices: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        a: Vec3,
        b: Vec3,
        c: Vec3,
    ) {
        let base = vertices.len() as u32;
        let normal = (b - a).cross(c - a).normalize();
        for point in [a, b, c] {
            vertices.push(Vertex::new(
                [point.x, point.y, point.z],
                [normal.x, normal.y, normal.z],
                [0.0, 0.0],
            ));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    #[allow(clippy::too_many_arguments)]
    fn cylinder(
        vertices: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        u: Vec3,
        v: Vec3,
        w: Vec3,
        from: f32,
        to: f32,
        radius: f32,
        segments: u32,
    ) {
        for i in 0..segments {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            let b = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let ring =
                |angle: f32, height: f32| w * height + (u * angle.cos() + v * angle.sin()) * radius;
            let a0 = ring(a, from);
            let b0 = ring(b, from);
            let a1 = ring(a, to);
            let b1 = ring(b, to);
            push_triangle(vertices, indices, a0, b0, a1);
            push_triangle(vertices, indices, b0, b1, a1);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn cone(
        vertices: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
        u: Vec3,
        v: Vec3,
        w: Vec3,
        from: f32,
        radius: f32,
        length: f32,
        segments: u32,
    ) {
        let tip = w * (from + length);
        for i in 0..segments {
            let a = i as f32 / segments as f32 * std::f32::consts::TAU;
            let b = (i + 1) as f32 / segments as f32 * std::f32::consts::TAU;
            let ring = |angle: f32| w * from + (u * angle.cos() + v * angle.sin()) * radius;
            push_triangle(vertices, indices, ring(a), ring(b), tip);
            // Base cap, so the cone reads as a solid body from any angle.
            push_triangle(vertices, indices, ring(b), ring(a), w * from);
        }
    }

    fn cube(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, center: Vec3, size: f32) {
        let h = size * 0.5;
        let corners = [
            Vec3::new(-h, -h, -h),
            Vec3::new(h, -h, -h),
            Vec3::new(h, h, -h),
            Vec3::new(-h, h, -h),
            Vec3::new(-h, -h, h),
            Vec3::new(h, -h, h),
            Vec3::new(h, h, h),
            Vec3::new(-h, h, h),
        ];
        let faces = [
            [0, 1, 2, 3],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [2, 3, 7, 6],
            [0, 3, 7, 4],
            [1, 2, 6, 5],
        ];
        for face in faces {
            let a = center + corners[face[0]];
            let b = center + corners[face[1]];
            let c = center + corners[face[2]];
            let d = center + corners[face[3]];
            push_triangle(vertices, indices, a, b, c);
            push_triangle(vertices, indices, a, c, d);
        }
    }

    /// Unity Move tool: thin shaft ending in a short cone, plus a flat square
    /// handle in the plane spanned by the two remaining axes.
    pub fn move_arrow(axis: usize) -> Mesh {
        let (u, v, w) = basis(axis);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        cylinder(&mut vertices, &mut indices, u, v, w, 0.00, 0.80, 0.0075, 8);
        cone(&mut vertices, &mut indices, u, v, w, 0.80, 0.052, 0.20, 18);
        Mesh::new(vertices, indices, format!("gizmo_move_{axis}"))
    }

    /// Unity Move tool plane handle: square between the two axes orthogonal to
    /// `axis`, from 0.30 to 0.62 of the gizmo radius.
    pub fn move_plane(axis: usize) -> Mesh {
        let (u, v, w) = basis(axis);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let (inner, outer) = (0.32, 0.62);
        let corners = [
            u * inner + v * inner,
            u * outer + v * inner,
            u * outer + v * outer,
            u * inner + v * outer,
        ];
        let base = vertices.len() as u32;
        for corner in corners {
            vertices.push(Vertex::new(
                [corner.x, corner.y, corner.z],
                [w.x, w.y, w.z],
                [0.0, 0.0],
            ));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        Mesh::new(vertices, indices, format!("gizmo_plane_{axis}"))
    }

    /// Unity Rotate tool: full ring on the plane orthogonal to `axis`.
    pub fn ring(axis: usize) -> Mesh {
        let (u, v, w) = basis(axis);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let major = 64u32;
        let minor = 6u32;
        let radius = 1.0;
        let tube = 0.011;
        for i in 0..major {
            let theta = i as f32 / major as f32 * std::f32::consts::TAU;
            let next = (i + 1) as f32 / major as f32 * std::f32::consts::TAU;
            let point = |angle: f32, phi: f32| {
                let radial = u * angle.cos() + v * angle.sin();
                radial * (radius + tube * phi.cos()) + w * (tube * phi.sin())
            };
            for j in 0..minor {
                let phi = j as f32 / minor as f32 * std::f32::consts::TAU;
                let phi_next = (j + 1) as f32 / minor as f32 * std::f32::consts::TAU;
                push_triangle(
                    &mut vertices,
                    &mut indices,
                    point(theta, phi),
                    point(next, phi),
                    point(theta, phi_next),
                );
                push_triangle(
                    &mut vertices,
                    &mut indices,
                    point(next, phi),
                    point(next, phi_next),
                    point(theta, phi_next),
                );
            }
        }
        Mesh::new(vertices, indices, format!("gizmo_ring_{axis}"))
    }

    /// Unity Scale tool: thin shaft ending in a small cube.
    pub fn scale_handle(axis: usize) -> Mesh {
        let (u, v, w) = basis(axis);
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        cylinder(&mut vertices, &mut indices, u, v, w, 0.0, 0.86, 0.0075, 8);
        cube(&mut vertices, &mut indices, w * 0.90, 0.09);
        Mesh::new(vertices, indices, format!("gizmo_scale_{axis}"))
    }

    /// Center handle shared by the Move and Scale tools.
    pub fn center_cube() -> Mesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        cube(&mut vertices, &mut indices, Vec3::new(0.0, 0.0, 0.0), 0.07);
        Mesh::new(vertices, indices, "gizmo_center".to_string())
    }
}

pub struct GpuMesh {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub index_count: u32,
    pub half_extents: [f32; 3],
    pub name: String,
}

impl GpuMesh {
    pub fn half_extents(vertices: &[Vertex]) -> [f32; 3] {
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            for axis in 0..3 {
                min[axis] = min[axis].min(vertex.position[axis]);
                max[axis] = max[axis].max(vertex.position[axis]);
            }
        }
        [
            (max[0] - min[0]) * 0.5,
            (max[1] - min[1]) * 0.5,
            (max[2] - min[2]) * 0.5,
        ]
    }
}
