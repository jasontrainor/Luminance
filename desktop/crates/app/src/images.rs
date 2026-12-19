//! Image loading for the UI: bytes come from the Jellyfin client (disk-cached there), decoding
//! happens on worker threads, and only the finished pixel buffer crosses to the UI thread.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::collections::{HashMap, HashSet, VecDeque};

/// What to load: (item id, image kind, tag, width). Also the cache key.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub item_id: String,
    pub kind: jellyfin_client::ImageType,
    pub tag: Option<String>,
    pub width: u32,
}

/// Decodes JPEG/PNG/WebP into a buffer the UI thread can turn into a `slint::Image`.
pub fn decode(bytes: &[u8]) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (w, h) = img.dimensions();
    Some(SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(img.as_raw(), w, h))
}

/// Decoded images held on the UI thread, with a simple LRU bound by pixel count.
pub struct ImageCache {
    images: HashMap<ImageKey, Image>,
    order: VecDeque<ImageKey>,
    pixels: usize,
    max_pixels: usize,
    pending: HashSet<ImageKey>,
    failed: HashSet<ImageKey>,
}

impl ImageCache {
    pub fn new(max_megapixels: usize) -> Self {
        Self {
            images: HashMap::new(),
            order: VecDeque::new(),
            pixels: 0,
            max_pixels: max_megapixels * 1_000_000,
            pending: HashSet::new(),
            failed: HashSet::new(),
        }
    }

    pub fn get(&mut self, key: &ImageKey) -> Option<Image> {
        let img = self.images.get(key)?.clone();
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            let k = self.order.remove(pos).unwrap();
            self.order.push_back(k);
        }
        Some(img)
    }

    /// True if the caller should start loading `key` (not cached, not in flight, not failed).
    pub fn should_load(&mut self, key: &ImageKey) -> bool {
        if self.images.contains_key(key) || self.pending.contains(key) || self.failed.contains(key) {
            return false;
        }
        self.pending.insert(key.clone());
        true
    }

    pub fn insert(&mut self, key: ImageKey, buffer: Option<SharedPixelBuffer<Rgba8Pixel>>) -> Option<Image> {
        self.pending.remove(&key);
        let Some(buffer) = buffer else {
            self.failed.insert(key);
            return None;
        };
        let px = (buffer.width() * buffer.height()) as usize;
        let img = Image::from_rgba8(buffer);
        self.images.insert(key.clone(), img.clone());
        self.order.push_back(key);
        self.pixels += px;
        while self.pixels > self.max_pixels && self.order.len() > 1 {
            if let Some(old) = self.order.pop_front()
                && let Some(i) = self.images.remove(&old)
            {
                let s = i.size();
                self.pixels = self.pixels.saturating_sub((s.width * s.height) as usize);
            }
        }
        Some(img)
    }
}
