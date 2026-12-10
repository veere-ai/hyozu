use std::fmt;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use crate::widget::graphics::text::cosmic_text::fontdb;

/// The font file and instance a [`Run`](super::Run) was shaped with.
///
/// Glyph ids in a run index into this face, so a vector writer embeds or
/// subsets [`Face::data`] and places the ids as they are.
#[derive(Clone)]
pub struct Face {
    data: Arc<dyn AsRef<[u8]> + Send + Sync>,
    index: u32,
    name: String,
    weight: u16,
}

impl Face {
    /// Resolves the face cosmic-text shaped a glyph with.
    ///
    /// Shares the font database's bytes where it holds them in memory and
    /// copies them only from a font it reads off disk.
    pub(super) fn resolve(database: &fontdb::Database, id: fontdb::ID, weight: fontdb::Weight) -> Option<Self> {
        let info = database.face(id)?;
        let data: Arc<dyn AsRef<[u8]> + Send + Sync> = match &info.source {
            fontdb::Source::Binary(data) | fontdb::Source::SharedFile(_, data) => Arc::clone(data),
            _ => database.with_face_data(id, |data, _| Arc::new(data.to_vec()))?,
        };
        Some(Self {
            data,
            index: info.index,
            name: info.post_script_name.clone(),
            weight: weight.0,
        })
    }

    /// The bytes of the font file, which may hold several faces.
    pub fn data(&self) -> &[u8] {
        (*self.data).as_ref()
    }

    /// The face's index within a font collection; `0` for a single face.
    pub fn index(&self) -> u32 {
        self.index
    }

    /// The face's PostScript name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The weight the face was instanced at, which selects a variable
    /// font's `wght` axis.
    pub fn weight(&self) -> u16 {
        self.weight
    }

    fn address(&self) -> usize {
        Arc::as_ptr(&self.data).cast::<u8>() as usize
    }
}

impl PartialEq for Face {
    fn eq(&self, other: &Self) -> bool {
        self.address() == other.address() && self.index == other.index && self.weight == other.weight
    }
}

impl Eq for Face {}

impl Hash for Face {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.address().hash(state);
        self.index.hash(state);
        self.weight.hash(state);
    }
}

impl fmt::Debug for Face {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Face")
            .field("name", &self.name)
            .field("index", &self.index)
            .field("weight", &self.weight)
            .finish_non_exhaustive()
    }
}
