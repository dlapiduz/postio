#[derive(Debug, Default)]
pub struct ZoomSaves {
    pending: Vec<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadBack {
    Apply,
    Overtaken,
}

impl ZoomSaves {
    pub fn saved(&mut self, zoom: u16) {
        self.pending.push(zoom);
    }

    pub fn read_back(&mut self, zoom: u16) -> ReadBack {
        let Some(at) = self.pending.iter().position(|saved| *saved == zoom) else {
            return ReadBack::Apply;
        };
        let overtaken = at + 1 < self.pending.len();
        self.pending.drain(..=at);
        if overtaken {
            ReadBack::Overtaken
        } else {
            ReadBack::Apply
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_save_read_back_after_a_newer_one_is_overtaken() {
        let mut saves = ZoomSaves::default();
        saves.saved(110);
        saves.saved(100);
        assert_eq!(saves.read_back(110), ReadBack::Overtaken);
        assert_eq!(saves.read_back(100), ReadBack::Apply);
    }

    #[test]
    fn the_latest_save_and_a_hand_edit_apply() {
        let mut saves = ZoomSaves::default();
        saves.saved(110);
        assert_eq!(saves.read_back(110), ReadBack::Apply);
        assert_eq!(saves.read_back(150), ReadBack::Apply, "never saved here");
    }

    #[test]
    fn a_read_back_settles_every_save_before_it() {
        let mut saves = ZoomSaves::default();
        saves.saved(110);
        saves.saved(120);
        saves.saved(100);
        assert_eq!(saves.read_back(120), ReadBack::Overtaken);
        assert_eq!(
            saves.read_back(110),
            ReadBack::Apply,
            "settled, so now a hand edit"
        );
    }
}
