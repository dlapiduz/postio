use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::Receiver;

use gtk::cairo;
use gtk::prelude::*;
use postio_render::thread::Renderer;
use postio_render::tile::{TileSpec, rasterize_tile, tile_width};
use postio_render::{RenderRequest, RenderedDocument, Resources, Theme, Viewport};

const CSS_PX_PER_POINT: f64 = 96.0 / 72.0;

#[derive(Default)]
struct Job {
    renderer: Option<Renderer>,
    pending: Option<Receiver<RenderedDocument>>,
    document: Option<RenderedDocument>,
    bottoms: Vec<f64>,
}

pub fn print(
    parent: &gtk::Window,
    document: String,
    export_to: Option<std::path::PathBuf>,
    done: impl FnOnce(usize) + 'static,
) {
    let parent = parent.clone();
    gtk::glib::idle_add_local_once(move || done(run(&parent, document, export_to)));
}

fn run(parent: &gtk::Window, document: String, export_to: Option<std::path::PathBuf>) -> usize {
    let operation = gtk::PrintOperation::new();
    operation.set_unit(gtk::Unit::Points);
    let job = Rc::new(RefCell::new(Job::default()));
    {
        let job = Rc::clone(&job);
        operation.connect_begin_print(move |_, context| {
            let dpi = context.dpi_x().max(72.0);
            let renderer = Renderer::new(crate::body_view::font_set());
            let pending = renderer.request(RenderRequest {
                generation: 1,
                document: document.clone(),
                plain_text: String::new(),
                fallback: None,
                over_cap: None,
                resources: Arc::new(Resources::new()),
                viewport: Viewport {
                    width: context.width() * CSS_PX_PER_POINT,
                    hidpi_scale: dpi / 96.0,
                    zoom: 1.0,
                },
                theme: Theme {
                    dark: false,
                    high_contrast: false,
                },
                darkened: Vec::new(),
                toggled_folds: Vec::new(),
                reader_view: Vec::new(),
            });
            let mut job = job.borrow_mut();
            job.renderer = Some(renderer);
            job.pending = Some(pending);
        });
    }
    {
        let job = Rc::clone(&job);
        operation.connect_paginate(move |operation, context| {
            let mut job = job.borrow_mut();
            let Some(document) = job
                .pending
                .as_ref()
                .and_then(|pending| pending.try_recv().ok())
            else {
                return false;
            };
            let tops: Vec<f64> = document
                .messages
                .iter()
                .map(|message| message.rect.y0)
                .collect();
            let page = context.height() * CSS_PX_PER_POINT;
            job.bottoms = postio_render::print::page_bottoms(
                &document.text,
                &tops,
                document.size.height,
                page,
            );
            operation.set_n_pages(job.bottoms.len().max(1) as i32);
            job.document = Some(document);
            job.pending = None;
            true
        });
    }
    {
        let job = Rc::clone(&job);
        operation.connect_draw_page(move |_, context, page| {
            let job = job.borrow();
            let Some(document) = job.document.as_ref() else {
                return;
            };
            let page = page.max(0) as usize;
            let top = if page == 0 {
                0.0
            } else {
                job.bottoms.get(page - 1).copied().unwrap_or(0.0)
            };
            let bottom = job
                .bottoms
                .get(page)
                .copied()
                .unwrap_or(document.size.height);
            paint_band(&context.cairo_context(), document, top, bottom);
        });
    }
    if let Some(path) = &export_to {
        operation.set_export_filename(path);
    }
    let action = if export_to.is_some() {
        gtk::PrintOperationAction::Export
    } else {
        gtk::PrintOperationAction::PrintDialog
    };
    if let Err(error) = operation.run(action, Some(parent)) {
        tracing::warn!(%error, "printing failed");
        return 0;
    }
    job.borrow().bottoms.len()
}

fn paint_band(cairo: &cairo::Context, document: &RenderedDocument, top: f64, bottom: f64) {
    let scale = document.scale;
    let width = tile_width(document);
    let tile = TileSpec {
        top: (top * scale).floor() as u32,
        height: ((bottom - top) * scale).ceil().max(1.0) as u32,
    };
    let mut rgba = vec![0u8; width as usize * tile.height as usize * 4];
    rasterize_tile(document, tile, &mut rgba);
    premultiplied_rgba_to_cairo_argb32_little_endian(&mut rgba);
    let stride = width as i32 * 4;
    let Ok(surface) = cairo::ImageSurface::create_for_data(
        rgba,
        cairo::Format::ARgb32,
        width as i32,
        tile.height as i32,
        stride,
    ) else {
        return;
    };
    let points = 1.0 / (CSS_PX_PER_POINT * scale);
    cairo.save().ok();
    cairo.scale(points, points);
    let _ = cairo.set_source_surface(&surface, 0.0, 0.0);
    let _ = cairo.paint();
    cairo.restore().ok();
}

fn premultiplied_rgba_to_cairo_argb32_little_endian(pixels: &mut [u8]) {
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
}
