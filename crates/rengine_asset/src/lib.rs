//! Asset import: PNG/JPG images and glTF 2.0 meshes.

use rengine_render::{Mesh, Vertex};
use std::error::Error;
use std::fmt;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn from_path(path: &Path) -> Result<Self, AssetError> {
        let image = image::open(path).map_err(|error| AssetError::Image(error.to_string()))?;
        Ok(Self::from_dynamic(image.to_rgba8()))
    }

    fn from_dynamic(image: image::RgbaImage) -> Self {
        let (width, height) = image.dimensions();
        Self {
            width,
            height,
            pixels: image.into_raw(),
        }
    }

    fn from_gltf(data: &gltf::image::Data) -> Self {
        let pixels = match data.format {
            gltf::image::Format::R8 => expand_r8(&data.pixels),
            gltf::image::Format::R8G8 => expand_rg8(&data.pixels),
            gltf::image::Format::R8G8B8 => expand_rgb8(&data.pixels),
            gltf::image::Format::R8G8B8A8 => data.pixels.clone(),
            _ => expand_rgba16(&data.pixels, data.format),
        };
        Self {
            width: data.width,
            height: data.height,
            pixels,
        }
    }

    pub fn handle(&self, renderer: &mut rengine_render::Renderer) -> Result<usize, AssetError> {
        renderer
            .upload_rgba(&self.pixels, self.width, self.height)
            .map_err(|error| AssetError::Gpu(error.to_string()))
    }
}

fn expand_r8(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len() * 4);
    for value in source {
        out.extend_from_slice(&[*value, *value, *value, 255]);
    }
    out
}

fn expand_rg8(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len() * 2);
    for pair in source.chunks_exact(2) {
        out.extend_from_slice(&[pair[0], pair[0], pair[0], pair[1]]);
    }
    out
}

fn expand_rgb8(source: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(source.len() / 3 * 4);
    for pixel in source.chunks_exact(3) {
        out.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    out
}

fn expand_rgba16(source: &[u8], format: gltf::image::Format) -> Vec<u8> {
    let mut out = Vec::new();
    for pixel in source.chunks_exact(8) {
        let read = |index: usize| {
            let value = u16::from_le_bytes([pixel[index * 2], pixel[index * 2 + 1]]);
            (value >> 8) as u8
        };
        match format {
            gltf::image::Format::R16G16B16A16 => {
                out.extend_from_slice(&[read(0), read(1), read(2), read(3)]);
            }
            gltf::image::Format::R16G16B16 => {
                out.extend_from_slice(&[read(0), read(1), read(2), 255]);
            }
            _ => out.extend_from_slice(&[255, 255, 255, 255]),
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct LoadedMesh {
    pub name: String,
    pub mesh: Mesh,
    pub texture: Option<RgbaImage>,
}

#[derive(Debug)]
pub enum AssetError {
    Image(String),
    Gltf(String),
    Gpu(String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Image(message) => write!(f, "image error: {message}"),
            Self::Gltf(message) => write!(f, "glTF error: {message}"),
            Self::Gpu(message) => write!(f, "GPU upload error: {message}"),
        }
    }
}

impl Error for AssetError {}
impl From<gltf::Error> for AssetError {
    fn from(error: gltf::Error) -> Self {
        Self::Gltf(error.to_string())
    }
}

pub fn load_image(path: &Path) -> Result<RgbaImage, AssetError> {
    RgbaImage::from_path(path)
}

/// Load every primitive of every mesh in a glTF file.
pub fn load_gltf(path: &Path) -> Result<Vec<LoadedMesh>, AssetError> {
    let (document, buffers, images) = gltf::import(path)?;
    let mut result = Vec::new();

    for mesh in document.meshes() {
        for primitive in mesh.primitives() {
            let reader =
                primitive.reader(|buffer| buffers.get(buffer.index()).map(|d| d.0.as_slice()));
            let positions: Vec<[f32; 3]> = match reader.read_positions() {
                Some(iter) => iter.collect(),
                None => continue,
            };
            let normals: Vec<[f32; 3]> = reader
                .read_normals()
                .map(|iter| iter.collect())
                .unwrap_or_else(|| vec![[0.0, 1.0, 0.0]; positions.len()]);
            let uvs: Vec<[f32; 2]> = reader
                .read_tex_coords(0)
                .map(|iter| iter.into_f32().collect())
                .unwrap_or_else(|| vec![[0.0, 0.0]; positions.len()]);

            let indices: Vec<u32> = match reader.read_indices() {
                Some(reader) => reader.into_u32().collect(),
                None => (0..positions.len() as u32).collect(),
            };

            let vertices = positions
                .into_iter()
                .zip(normals)
                .zip(uvs)
                .map(|((position, normal), uv)| Vertex::new(position, normal, uv))
                .collect();

            let texture = primitive
                .material()
                .pbr_metallic_roughness()
                .base_color_texture()
                .and_then(|info| images.get(info.texture().source().index()))
                .map(RgbaImage::from_gltf);

            result.push(LoadedMesh {
                name: format!("{}_{}", mesh.name().unwrap_or("mesh"), result.len()),
                mesh: Mesh::new(vertices, indices, mesh.name().unwrap_or("mesh").to_string()),
                texture,
            });
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::load_image;

    #[test]
    fn loads_png_rgba() {
        let path = std::env::temp_dir().join("rengine_asset_test.png");
        let image = image::RgbaImage::from_pixel(4, 3, image::Rgba([12, 34, 56, 255]));
        image.save(&path).unwrap();
        let loaded = load_image(&path).unwrap();
        assert_eq!((loaded.width, loaded.height), (4, 3));
        assert_eq!(&loaded.pixels[0..4], &[12, 34, 56, 255]);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn gltf_rgb8_expands_alpha() {
        assert_eq!(super::expand_rgb8(&[12, 34, 56]), [12, 34, 56, 255]);
    }
}
