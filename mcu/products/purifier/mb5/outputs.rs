//! Audible feedback, interlock behavior, wear and indication for this product.
use crate::outputs::*;
use crate::tone::SoundSet;
pub(crate) const OUTPUTS: OutputProfile = four_series_defaults(SoundSet::HighPiezo);
