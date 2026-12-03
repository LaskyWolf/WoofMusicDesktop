//! Swift `CrateDigRound.swift`: the rules of Crate Dig, without its drawing.

/// One round: find the record each clue comes from. Records go back in their
/// place, so remembering where they are makes the round easier. Desktop has
/// no VoiceOver, so every round is timed.
#[derive(Debug, Clone)]
pub struct CrateDigRound {
    /// The record the clue comes from.
    pub target: usize,
    pub found: u32,
    pub time_left: f64,
    /// The records whose covers make good clues.
    clues: Vec<usize>,
}

impl CrateDigRound {
    pub const RECORD_COUNT: usize = 12;
    pub const SECONDS: f64 = 45.0;
    /// Seconds a wrong record costs.
    pub const PENALTY: f64 = 3.0;

    /// `plain` says which records have a cover too plain for a clue.
    pub fn new(plain: &[bool]) -> Self {
        let good: Vec<usize> = (0..plain.len()).filter(|&index| !plain[index]).collect();
        // The same clue never comes twice in a row, so it takes two.
        let clues = if good.len() > 1 {
            good
        } else {
            (0..plain.len()).collect()
        };
        let mut round = Self {
            target: 0,
            found: 0,
            time_left: Self::SECONDS,
            clues,
        };
        // Not the record in front at the start.
        round.target = round.clue_besides(0);
        round
    }

    fn clue_besides(&self, record: usize) -> usize {
        let others = self.clues.iter().copied().filter(|&clue| clue != record);
        fastrand::choice(others.collect::<Vec<_>>()).unwrap_or(record)
    }

    pub fn is_over(&self) -> bool {
        self.time_left <= 0.0
    }

    pub fn spend(&mut self, seconds: f64) {
        self.time_left = (self.time_left - seconds).max(0.0);
    }

    /// Whether it's the right record. That brings the next clue, and a wrong
    /// one costs time.
    pub fn pull(&mut self, record: usize) -> bool {
        if self.is_over() {
            return false;
        }
        if record != self.target {
            self.spend(Self::PENALTY);
            return false;
        }
        self.found += 1;
        self.target = self.clue_besides(record);
        true
    }
}

/// Compares covers by a small copy of their pixels, with 4 bytes for each:
/// red, green, blue and one that isn't used.
pub struct CoverSample;

impl CoverSample {
    /// How many pixels wide and high the copy is.
    pub const SIDE: u32 = 16;
    /// Average differences, out of 255. Two saved copies of one cover differ
    /// a little.
    const SAME_LIMIT: f64 = 10.0;
    const PLAIN_LIMIT: f64 = 8.0;

    pub fn is_same(first: &[u8], second: &[u8]) -> bool {
        if first.len() != second.len() || first.is_empty() {
            return false;
        }
        let difference: u32 = first
            .iter()
            .zip(second)
            .enumerate()
            .filter(|(index, _)| index % 4 != 3)
            .map(|(_, (a, b))| u32::from(a.abs_diff(*b)))
            .sum();
        f64::from(difference) / ((first.len() / 4 * 3) as f64) < Self::SAME_LIMIT
    }

    /// Nearly one colour.
    pub fn is_plain(sample: &[u8]) -> bool {
        let pixels = sample.len() / 4;
        if pixels == 0 {
            return true;
        }
        let difference: f64 = (0..3)
            .map(|channel| {
                let values = || {
                    sample
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|pixel| f64::from(pixel[channel]))
                };
                let average = values().sum::<f64>() / pixels as f64;
                values().map(|value| (value - average).abs()).sum::<f64>()
            })
            .sum();
        difference / ((pixels * 3) as f64) < Self::PLAIN_LIMIT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COUNT: usize = CrateDigRound::RECORD_COUNT;

    #[test]
    fn the_right_record_scores_and_changes_the_clue_and_a_wrong_one_costs_time() {
        let plain: Vec<bool> = (0..COUNT).map(|record| record < 4).collect();
        for _ in 0..200 {
            let mut round = CrateDigRound::new(&plain);
            assert!(round.target != 0 && !plain[round.target]);
            for pull in 1..=20 {
                let old = round.target;
                assert!(round.pull(old));
                assert_eq!(round.found, pull);
                assert!(round.target != old && !plain[round.target]);
            }
            assert!(!round.pull(0));
            assert_eq!(round.found, 20);
            let left = CrateDigRound::SECONDS - CrateDigRound::PENALTY;
            assert_eq!(round.time_left, left);
            round.spend(left - 1.0);
            assert!(!round.is_over());
            // The last penalty can't go below zero, and nothing counts once
            // the round is over.
            assert!(!round.pull(0));
            assert!(round.is_over());
            assert_eq!(round.time_left, 0.0);
            assert!(!round.pull(round.target));
            assert_eq!(round.found, 20);
        }
    }

    #[test]
    fn with_fewer_than_two_good_covers_every_record_can_be_a_clue() {
        let plain: Vec<bool> = (0..COUNT).map(|record| record != 5).collect();
        let seen: std::collections::HashSet<usize> = (0..500)
            .map(|_| CrateDigRound::new(&plain).target)
            .collect();
        assert_eq!(seen.len(), COUNT - 1);
    }

    #[test]
    fn covers_are_the_same_or_plain_by_their_average_difference() {
        let sample = |color: &dyn Fn(u32) -> [u8; 3]| -> Vec<u8> {
            (0..CoverSample::SIDE * CoverSample::SIDE)
                .flat_map(|pixel| {
                    let [r, g, b] = color(pixel);
                    [r, g, b, 255]
                })
                .collect()
        };
        let red = sample(&|_| [200, 20, 20]);
        let stripes = sample(&|pixel| [[200, 20, 20], [20, 20, 200]][pixel as usize % 2]);
        let near = sample(&|pixel| [196 + (pixel % 8) as u8, 22, 18]);
        assert!(CoverSample::is_same(&red, &near));
        assert!(!CoverSample::is_same(&red, &stripes));
        assert!(!CoverSample::is_same(&[], &[]) && !CoverSample::is_same(&red, &[]));
        // A colour with different amounts of red, green and blue is plain too.
        assert!(CoverSample::is_plain(&red) && CoverSample::is_plain(&[]));
        assert!(!CoverSample::is_plain(&stripes));
    }
}
