//! Texture cache, bind-group management, and VRAM usage accounting.

use std::collections::HashMap;

pub struct GpuTexture {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub bind_group: wgpu::BindGroup,
    pub width: u32,
    pub height: u32,
    pub bytes: usize,
}

/// Manages RGBA8 GPU textures (images, atlases, compatibility layers) with bounded lookup.
pub struct TextureManager {
    pub sampler: wgpu::Sampler,
    textures: HashMap<u64, GpuTexture>,
    next_id: u64,
    total_bytes: usize,
    glyph_atlas_id: Option<u64>,
    glyph_uv: HashMap<u64, [f32; 4]>,
    glyph_shelf: (u32, u32, u32),
}

impl TextureManager {
    pub fn new(device: &wgpu::Device) -> Self {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("haze-linear-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        Self {
            sampler,
            textures: HashMap::new(),
            next_id: 1,
            total_bytes: 0,
            glyph_atlas_id: None,
            glyph_uv: HashMap::new(),
            glyph_shelf: (0, 0, 0),
        }
    }

    pub fn create_rgba8(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        label: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> u64 {
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
            size,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(label),
            layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        let bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        let id = self.next_id;
        self.next_id += 1;
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        self.textures.insert(id, GpuTexture { texture, view, bind_group, width, height, bytes });
        id
    }

    pub fn get(&self, id: u64) -> Option<&GpuTexture> {
        self.textures.get(&id)
    }

    pub fn ensure_glyph_atlas(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
    ) -> u64 {
        if let Some(id) = self.glyph_atlas_id {
            return id;
        }
        let width = 1024u32;
        let height = 1024u32;
        let rgba = vec![0u8; (width * height * 4) as usize];
        let id = self.create_rgba8(device, queue, layout, "haze-glyph-atlas", width, height, &rgba);
        self.glyph_atlas_id = Some(id);
        id
    }

    /// Uploads one glyph into the incremental shelf-packed glyph atlas.
    pub fn glyph_uv(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        key: u64,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<(u64, [f32; 4])> {
        if let Some(&uv) = self.glyph_uv.get(&key) {
            return self.glyph_atlas_id.map(|id| (id, uv));
        }
        if width == 0 || height == 0 {
            return None;
        }
        let atlas_id = self.ensure_glyph_atlas(device, queue, layout);
        let atlas_width = 1024u32;
        let atlas_height = 1024u32;
        let (mut x, mut y, mut row_height) = self.glyph_shelf;
        if x + width > atlas_width {
            x = 0;
            y = y.saturating_add(row_height);
            row_height = 0;
        }
        if y + height > atlas_height {
            return None;
        }
        let Some(atlas) = self.textures.get(&atlas_id) else { return None };
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &atlas.texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: Some(height) },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        let uv = [
            x as f32 / atlas_width as f32,
            y as f32 / atlas_height as f32,
            (x + width) as f32 / atlas_width as f32,
            (y + height) as f32 / atlas_height as f32,
        ];
        self.glyph_uv.insert(key, uv);
        x = x.saturating_add(width);
        row_height = row_height.max(height);
        self.glyph_shelf = (x, y, row_height);
        Some((atlas_id, uv))
    }

    pub fn remove(&mut self, id: u64) {
        if let Some(t) = self.textures.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(t.bytes);
        }
    }

    pub fn count(&self) -> usize {
        self.textures.len()
    }

    pub fn estimated_bytes(&self) -> usize {
        self.total_bytes
    }
}
