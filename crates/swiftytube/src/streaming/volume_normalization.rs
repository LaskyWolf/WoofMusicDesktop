/// YouTube's loudness normalization: louder streams are turned down by the difference, quieter play as is
pub struct VolumeNormalization;

impl VolumeNormalization {
    /// The gain to play a stream at, in dB; never above zero
    pub fn gain_db(loudness_db: Option<f64>) -> f64 {
        match loudness_db {
            Some(loudness_db) if loudness_db.is_finite() => (-loudness_db).min(0.0),
            _ => 0.0,
        }
    }

    /// The same gain as a volume factor, for players that take one
    pub fn volume(loudness_db: Option<f64>) -> f64 {
        10_f64.powf(Self::gain_db(loudness_db) / 20.0)
    }
}
