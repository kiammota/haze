//! UI texture cache, bind groups, and VRAM usage accounting.

use std::collections::HashMap;

const GLYPH_PAGE_SIZE: u32 = 1024;
const GLYPH_CACHE_BUDGET: usize = 64 << 20;

#[derive(Default)]
struct Shelf {
    x: u32,
    y: u32,
    height: u32,
}

impl Shelf {
    /// Reserve a transparent one-pixel border for linear sampling.
    fn allocate(&mut self, width: u32, height: u32, size: u32) -> Option<(u32, u32)> {
        let w = width.checked_add(2)?;
        let h = height.checked_add(2)?;
        if w > size || h > size {
            return None;
        }
        let (mut x, mut y, mut row) = (self.x, self.y, self.height);
        if x + w > size {
            x = 0;
            y = y.checked_add(row)?;
            row = 0;
        }
        if y.checked_add(h)? > size {
            return None;
        }
        self.x = x + w;
        self.y = y;
        self.height = row.max(h);
        Some((x + 1, y + 1))
    }
}

struct GlyphPage {
    id: u64,
    size: u32,
    shelf: Shelf,
    used: u64,
}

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
    glyph_pages: Vec<GlyphPage>,
    glyph_uv: HashMap<u64, (u64, [f32; 4])>,
    glyph_frame: u64,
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
            glyph_pages: Vec::new(),
            glyph_uv: HashMap::new(),
            glyph_frame: 0,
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
        if let Some(page) = self.glyph_pages.last() {
            return page.id;
        }
        self.add_glyph_page(device, queue, layout, GLYPH_PAGE_SIZE)
    }

    fn add_glyph_page(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layout: &wgpu::BindGroupLayout,
        size: u32,
    ) -> u64 {
        let rgba = vec![0u8; size as usize * size as usize * 4];
        let id = self.create_rgba8(device, queue, layout, "haze-glyph-atlas", size, size, &rgba);
        self.glyph_pages.push(GlyphPage { id, size, shelf: Shelf::default(), used: self.glyph_frame });
        id
    }

    /// Evict old pages between frames, after the previous frame has been submitted.
    /// A single frame may temporarily exceed the cache budget to keep its UVs valid.
    pub fn begin_glyph_frame(&mut self) {
        self.glyph_frame = self.glyph_frame.wrapping_add(1);
        self.trim_glyph_pages(GLYPH_CACHE_BUDGET);
    }

    fn trim_glyph_pages(&mut self, budget: usize) {
        let mut bytes: usize = self.glyph_pages.iter().map(|p| p.size as usize * p.size as usize * 4).sum();
        while bytes > budget {
            let Some(page) = self.glyph_pages.iter().min_by_key(|p| p.used) else { break };
            let (id, cost) = (page.id, page.size as usize * page.size as usize * 4);
            self.remove(id);
            bytes = bytes.saturating_sub(cost);
        }
    }

    /// Uploads one glyph into a shelf-packed page. Pages used in this frame are never overwritten.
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
        if let Some(&(id, uv)) = self.glyph_uv.get(&key) {
            if let Some(page) = self.glyph_pages.iter_mut().find(|p| p.id == id) {
                page.used = self.glyph_frame;
                return Some((id, uv));
            }
        }
        let needed = width.max(height).checked_add(2)?.checked_next_power_of_two()?.max(GLYPH_PAGE_SIZE);
        if width == 0 || height == 0 || needed > device.limits().max_texture_dimension_2d.min(4096) {
            return None;
        }
        let allocation = self.glyph_pages.last_mut().and_then(|page| {
            let pos = page.shelf.allocate(width, height, page.size)?;
            page.used = self.glyph_frame;
            Some((page.id, page.size, pos))
        });
        let (atlas_id, size, (x, y)) = match allocation {
            Some(a) => a,
            None => {
                let id = self.add_glyph_page(device, queue, layout, needed);
                let page = self.glyph_pages.last_mut()?;
                (id, needed, page.shelf.allocate(width, height, needed)?)
            }
        };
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
            x as f32 / size as f32,
            y as f32 / size as f32,
            (x + width) as f32 / size as f32,
            (y + height) as f32 / size as f32,
        ];
        self.glyph_uv.insert(key, (atlas_id, uv));
        Some((atlas_id, uv))
    }

    pub fn remove(&mut self, id: u64) {
        if self.glyph_pages.iter().any(|p| p.id == id) {
            self.glyph_pages.retain(|p| p.id != id);
            self.glyph_uv.retain(|_, (page, _)| *page != id);
        }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelves_keep_padding_and_reject_without_mutating() {
        let mut shelf = Shelf::default();
        assert_eq!(shelf.allocate(3, 2, 8), Some((1, 1)));
        assert_eq!(shelf.allocate(3, 2, 8), Some((1, 5)));
        assert_eq!(shelf.allocate(3, 2, 8), None);
        assert_eq!(shelf.allocate(1, 1, 8), Some((6, 5)));
        assert_eq!(shelf.allocate(u32::MAX, 1, 8), None);
    }

    #[test]
    fn glyph_pages_upload_and_reuse_on_a_headless_device() {
        let instance = wgpu::Instance::default();
        let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
            eprintln!("No headless GPU adapter available");
            return;
        };
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).unwrap();
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let mut textures = TextureManager::new(&device);
        textures.begin_glyph_frame();
        let rgba = vec![255; 900 * 900 * 4];
        let first = textures.glyph_uv(&device, &queue, &layout, 1, 900, 900, &rgba).unwrap();
        let second = textures.glyph_uv(&device, &queue, &layout, 2, 900, 900, &rgba).unwrap();
        assert_ne!(first.0, second.0);
        assert_eq!(textures.glyph_uv(&device, &queue, &layout, 1, 900, 900, &rgba).unwrap(), first);
        textures.begin_glyph_frame();
        // Touch the first page so the second is evicted by the reduced test budget.
        assert_eq!(textures.glyph_uv(&device, &queue, &layout, 1, 900, 900, &rgba).unwrap(), first);
        textures.trim_glyph_pages((GLYPH_PAGE_SIZE * GLYPH_PAGE_SIZE * 4) as usize);
        assert!(textures.glyph_uv.contains_key(&1));
        assert!(!textures.glyph_uv.contains_key(&2));
        let reloaded = textures.glyph_uv(&device, &queue, &layout, 2, 900, 900, &rgba).unwrap();
        assert_ne!(reloaded.0, second.0);
        textures.remove(first.0);
        assert!(!textures.glyph_uv.contains_key(&1));
        assert!(textures.glyph_uv.contains_key(&2));
    }
}
