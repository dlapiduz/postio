use crate::TextIndex;

pub fn page_bottoms(
    text: &TextIndex,
    message_tops: &[f64],
    height_px: f64,
    page_px: f64,
) -> Vec<f64> {
    let mut lines: Vec<(f64, f64)> = text
        .clusters
        .iter()
        .map(|cluster| (cluster.rect.y0, cluster.rect.y1))
        .collect();
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut bands: Vec<(f64, f64)> = Vec::new();
    for (top, bottom) in lines {
        match bands.last_mut() {
            Some(band) if top < band.1 => band.1 = band.1.max(bottom),
            _ => bands.push((top, bottom)),
        }
    }
    let mut breaks = Vec::new();
    let mut start = 0.0;
    while page_px > 0.0 && start + page_px < height_px {
        let limit = start + page_px;
        let mut cut = bands
            .iter()
            .find(|band| band.0 < limit && limit < band.1)
            .map_or(limit, |band| band.0);
        if cut <= start {
            cut = limit;
        }
        if let Some(header) = message_tops
            .iter()
            .copied()
            .filter(|top| {
                *top > start
                    && *top >= limit - page_px * SHARE_OF_A_PAGE_NO_HEADER_STARTS_IN
                    && *top <= cut
            })
            .reduce(f64::min)
        {
            cut = header;
        }
        breaks.push(cut);
        start = cut;
    }
    breaks.push(height_px);
    breaks
}

const SHARE_OF_A_PAGE_NO_HEADER_STARTS_IN: f64 = 0.15;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cluster, Rect, Rgb};

    fn lines(bands: &[(f64, f64)]) -> TextIndex {
        TextIndex {
            text: String::new(),
            clusters: bands
                .iter()
                .enumerate()
                .map(|(at, &(top, bottom))| Cluster {
                    range: at..at + 1,
                    rect: Rect::new(0.0, top, 10.0, bottom),
                    scope: String::new(),
                    color: Rgb::from_u8(0, 0, 0),
                    painted_ground: Rgb::from_u8(0, 0, 0),
                    line: at as u32,
                })
                .collect(),
        }
    }

    #[test]
    fn a_page_ends_before_the_line_it_would_cut() {
        let text = lines(&[(0.0, 20.0), (25.0, 45.0), (90.0, 110.0), (115.0, 135.0)]);
        assert_eq!(page_bottoms(&text, &[], 135.0, 100.0), [90.0, 135.0]);
    }

    #[test]
    fn a_page_that_ends_between_lines_is_full() {
        let text = lines(&[(0.0, 20.0), (120.0, 140.0)]);
        assert_eq!(page_bottoms(&text, &[], 140.0, 100.0), [100.0, 140.0]);
    }

    #[test]
    fn something_taller_than_a_page_is_cut_at_the_page() {
        let text = lines(&[(0.0, 250.0)]);
        assert_eq!(
            page_bottoms(&text, &[], 250.0, 100.0),
            [100.0, 200.0, 250.0]
        );
    }

    #[test]
    fn a_header_in_a_page_s_foot_starts_the_next_page() {
        let text = lines(&[(0.0, 20.0), (90.0, 98.0), (98.0, 130.0)]);
        assert_eq!(
            page_bottoms(&text, &[0.0, 90.0], 130.0, 100.0),
            [90.0, 130.0]
        );
        assert_eq!(
            page_bottoms(&text, &[0.0, 50.0], 130.0, 100.0),
            [98.0, 130.0],
            "a header with room under it stays"
        );
    }

    #[test]
    fn a_document_shorter_than_a_page_is_one_page() {
        assert_eq!(
            page_bottoms(&lines(&[(0.0, 20.0)]), &[0.0], 20.0, 100.0),
            [20.0]
        );
        assert_eq!(page_bottoms(&lines(&[]), &[], 0.0, 100.0), [0.0]);
    }
}
