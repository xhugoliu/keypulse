use crate::protocol::KeyEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hand {
    Left,
    Right,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KeyPosition {
    pub position: u16,
    pub row: u8,
    pub col: u8,
    pub hand: Hand,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub profile_id: &'static str,
    pub name: &'static str,
    pub matrix_rows: u8,
    pub matrix_cols: u8,
    pub layer_count: u8,
    pub positions: Vec<KeyPosition>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileError {
    UnknownMatrixCoordinate { row: u8, col: u8 },
}

impl Profile {
    pub fn position_for_matrix(&self, row: u8, col: u8) -> Result<u16, ProfileError> {
        self.positions
            .iter()
            .find(|position| position.row == row && position.col == col)
            .map(|position| position.position)
            .ok_or(ProfileError::UnknownMatrixCoordinate { row, col })
    }

    pub fn hand_for_position(&self, position: u16) -> Hand {
        self.positions
            .iter()
            .find(|entry| entry.position == position)
            .map(|entry| entry.hand)
            .unwrap_or(Hand::Unknown)
    }

    pub fn apply_position(&self, event: KeyEvent) -> Result<KeyEvent, ProfileError> {
        let Some(row) = event.row else {
            return Ok(event);
        };
        let Some(col) = event.col else {
            return Ok(event);
        };

        let position = self.position_for_matrix(row, col)?;
        Ok(KeyEvent { position, ..event })
    }
}

pub mod known_profiles {
    use super::{Hand, KeyPosition, Profile};

    pub fn xtips_minix() -> Profile {
        let mut positions = Vec::with_capacity(30);
        let mut position = 0_u16;

        for visual_row in 0..3_u8 {
            for col in 0..5_u8 {
                positions.push(KeyPosition {
                    position,
                    row: visual_row,
                    col,
                    hand: Hand::Left,
                });
                position += 1;
            }

            for col in 0..5_u8 {
                positions.push(KeyPosition {
                    position,
                    row: visual_row + 3,
                    col,
                    hand: Hand::Right,
                });
                position += 1;
            }
        }

        Profile {
            profile_id: "xtips-minix",
            name: "X.Tips miniX",
            matrix_rows: 6,
            matrix_cols: 5,
            layer_count: 9,
            positions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_minix_visual_order() {
        let profile = known_profiles::xtips_minix();

        assert_eq!(profile.position_for_matrix(0, 0), Ok(0));
        assert_eq!(profile.position_for_matrix(0, 4), Ok(4));
        assert_eq!(profile.position_for_matrix(3, 0), Ok(5));
        assert_eq!(profile.position_for_matrix(3, 4), Ok(9));
        assert_eq!(profile.position_for_matrix(1, 0), Ok(10));
        assert_eq!(profile.position_for_matrix(4, 4), Ok(19));
        assert_eq!(profile.position_for_matrix(2, 0), Ok(20));
        assert_eq!(profile.position_for_matrix(5, 4), Ok(29));
    }

    #[test]
    fn reports_hand_for_position() {
        let profile = known_profiles::xtips_minix();

        assert_eq!(profile.hand_for_position(0), Hand::Left);
        assert_eq!(profile.hand_for_position(5), Hand::Right);
        assert_eq!(profile.hand_for_position(99), Hand::Unknown);
    }
}
