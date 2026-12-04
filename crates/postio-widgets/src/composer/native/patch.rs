use std::ops::Range;

use gtk::prelude::*;
use postio_body::Patch;
use postio_ui::editor::session::BufferPatch;

use super::{Inner, image, render};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PatchStats {
    pub blocks: u32,
    pub deleted: u32,
    pub inserted: u32,
    pub operations: u32,
    pub tags: u32,
}

// Styling reads the session's projection, the last patch's: it runs once all the text is in.
pub(super) fn apply(inner: &Inner, patches: &[BufferPatch]) -> PatchStats {
    let buffer = &inner.buffer;
    let mut stats = PatchStats::default();
    let mut restyle: Option<Range<u32>> = None;
    inner.patching.set(true);
    for BufferPatch { patch, blocks, .. } in patches {
        if patch.delete.start < patch.delete.end {
            let mut from = buffer.iter_at_offset(patch.delete.start as i32);
            let mut to = buffer.iter_at_offset(patch.delete.end as i32);
            buffer.delete(&mut from, &mut to);
            stats.deleted += patch.delete.end - patch.delete.start;
            stats.operations += 1;
        }
        if !patch.insert.is_empty() {
            let mut at = buffer.iter_at_offset(patch.delete.start as i32);
            buffer.insert(&mut at, &patch.insert);
            stats.inserted += patch.insert.chars().count() as u32;
            stats.operations += 1;
        }
        stats.blocks += blocks;
        restyle = Some(widened(restyle, patch));
    }
    if let Some(range) = restyle {
        stats.operations += 2 * image::anchor(inner, range.clone());
        stats.tags = render::retag(inner, range);
    }
    inner.patching.set(false);
    stats
}

fn widened(earlier: Option<Range<u32>>, patch: &Patch) -> Range<u32> {
    let inserted = patch.insert.chars().count() as u32;
    let moved = |at: u32| {
        if at <= patch.delete.start {
            at
        } else if at >= patch.delete.end {
            at - (patch.delete.end - patch.delete.start) + inserted
        } else {
            patch.delete.start + inserted
        }
    };
    match earlier {
        Some(range) => {
            moved(range.start).min(patch.restyle.start)..moved(range.end).max(patch.restyle.end)
        }
        None => patch.restyle.clone(),
    }
}
