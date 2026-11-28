//! Overturning and sliding factors of safety.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FsResult {
    pub fs: f64,
    pub ok: bool,
}

/// Overturning: resisting moment / overturning moment.
pub fn overturning_fs(resisting: f64, overturning: f64, required: f64) -> FsResult {
    let fs = if overturning > 0.0 {
        resisting / overturning
    } else {
        f64::INFINITY
    };
    FsResult {
        fs,
        ok: fs >= required,
    }
}

/// Sliding: resisting force / driving force.
pub fn sliding_fs(resisting: f64, driving: f64, required: f64) -> FsResult {
    let fs = if driving > 0.0 {
        resisting / driving
    } else {
        f64::INFINITY
    };
    FsResult {
        fs,
        ok: fs >= required,
    }
}
