//! Global fluid selection and the 26.3 aquifer terrain paths.
mod config;
mod noise_based;
use crate::registry::BlockStateId;
use horizon_core::density::{DensitySampler, SamplerContext};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
};
pub use config::{AquiferConfig, AquiferField, AquiferSamplers};
pub use noise_based::{
    AquiferBlockStates, AquiferError, NoiseBasedAquifer, RegistryAquiferBlockStates,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FluidStatus {
    pub level: i32,
    pub state: BlockStateId,
}
impl FluidStatus {
    pub const fn at(self, y: i32, air: BlockStateId) -> BlockStateId {
        if y < self.level { self.state } else { air }
    }
}
pub trait FluidPicker: std::fmt::Debug + Send + Sync {
    fn compute(&self, position: [i32; 3]) -> FluidStatus;
    /// Whether the fluid's level can differ between columns at the same y
    /// ([`SurfaceFluidPicker`]). The noise aquifer then lets the global fluid
    /// (at the surface and in flooded aquifers) follow each block's own
    /// column; vanilla's pickers answer false.
    fn varies_by_column(&self) -> bool {
        false
    }
    /// The level a per-column surface fluid raises above the sea level in this
    /// column, if it does there.
    fn raised_level(&self, _column: [i32; 2]) -> Option<i32> {
        None
    }
}
impl<P: FluidPicker + ?Sized> FluidPicker for &P {
    fn compute(&self, position: [i32; 3]) -> FluidStatus {
        P::compute(self, position)
    }
    fn varies_by_column(&self) -> bool {
        P::varies_by_column(self)
    }
    fn raised_level(&self, column: [i32; 2]) -> Option<i32> {
        P::raised_level(self, column)
    }
}
/// State IDs must come from one immutable block registry. Default fluid can be
/// any registered block state; vanilla does not validate its material here.
#[derive(Clone, Copy, Debug)]
pub struct GlobalFluidPicker {
    sea_level: i32,
    default_fluid: BlockStateId,
    lava: BlockStateId,
    air: BlockStateId,
    disabled: bool,
}
impl GlobalFluidPicker {
    pub const fn new(
        sea_level: i32,
        default_fluid: BlockStateId,
        lava: BlockStateId,
        air: BlockStateId,
    ) -> Self {
        Self {
            sea_level,
            default_fluid,
            lava,
            air,
            disabled: false,
        }
    }
}
impl FluidPicker for GlobalFluidPicker {
    fn compute(&self, position: [i32; 3]) -> FluidStatus {
        let y = position[1];
        if self.disabled {
            FluidStatus {
                level: -4064,
                state: self.air,
            }
        } else if y < (-54).min(self.sea_level) {
            FluidStatus {
                level: -54,
                state: self.lava,
            }
        } else {
            FluidStatus {
                level: self.sea_level,
                state: self.default_fluid,
            }
        }
    }
}
/// Columns whose level a [`SurfaceFluidPicker`] keeps before it forgets them all.
const SURFACE_FLUID_COLUMNS: usize = 65536;
/// Horizon's water above the sea level for data-driven terrain: the global
/// fluid, whose level in each column is the larger of the sea level and the
/// noise router's `horizon:surface_fluid_level` there, floored. The function
/// is read at y 0, once per column, in its own sampler context (no beardifier
/// or blending fields); a sampling error or a non-finite value leaves the
/// column at the sea level. The lava below y -54 is unchanged. Without the
/// function this is the [`GlobalFluidPicker`], answer for answer. One picker
/// per aquifer: it keeps the levels it read.
#[derive(Debug)]
pub struct SurfaceFluidPicker {
    global: GlobalFluidPicker,
    levels: Option<ColumnLevels>,
}
#[derive(Debug)]
struct ColumnLevels {
    function: Arc<dyn DensitySampler>,
    /// The function's evaluation context and the levels read so far.
    known: Mutex<(SamplerContext, HashMap<[i32; 2], i32>)>,
}
impl SurfaceFluidPicker {
    pub fn new(global: GlobalFluidPicker, level: Option<Arc<dyn DensitySampler>>) -> Self {
        Self {
            global,
            levels: level.map(|function| ColumnLevels {
                function,
                known: Mutex::new((SamplerContext::cached(), HashMap::new())),
            }),
        }
    }
}
impl FluidPicker for SurfaceFluidPicker {
    fn compute(&self, position: [i32; 3]) -> FluidStatus {
        let [x, y, z] = position;
        // The global picker's default-fluid branch, at the column's level.
        if !self.global.disabled
            && y >= (-54).min(self.global.sea_level)
            && let Some(level) = self.raised_level([x, z])
        {
            return FluidStatus {
                level,
                state: self.global.default_fluid,
            };
        }
        self.global.compute(position)
    }
    fn varies_by_column(&self) -> bool {
        self.levels.is_some()
    }
    fn raised_level(&self, [x, z]: [i32; 2]) -> Option<i32> {
        let levels = self.levels.as_ref()?;
        let mut known = levels.known.lock().unwrap_or_else(PoisonError::into_inner);
        let (context, columns) = &mut *known;
        let level = match columns.get(&[x, z]) {
            Some(level) => *level,
            None => {
                let level = levels
                    .function
                    .sample_value(context, [x, 0, z])
                    .ok()
                    .filter(|value| value.is_finite())
                    .map_or(i32::MIN, |value| value.floor() as i32);
                if columns.len() >= SURFACE_FLUID_COLUMNS {
                    columns.clear();
                }
                columns.insert([x, z], level);
                level
            }
        };
        (level > self.global.sea_level).then_some(level)
    }
}
#[derive(Debug)]
pub struct DisabledAquifer<P> {
    picker: P,
    air: BlockStateId,
}
impl<P: FluidPicker> DisabledAquifer<P> {
    pub const fn new(picker: P, air: BlockStateId) -> Self {
        Self { picker, air }
    }
    /// None selects the generator's default solid block. Java DCMPL treats NaN
    /// as -1, so NaN and density <= zero call the picker; density > zero does not.
    pub fn compute_substance(&self, position: [i32; 3], density: f64) -> Option<BlockStateId> {
        if density > 0. {
            None
        } else {
            Some(self.picker.compute(position).at(position[1], self.air))
        }
    }
    pub const fn should_schedule_fluid_update(&self) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `level(x, z) = x` (a column function), counting its samples.
    #[derive(Debug, Default)]
    struct ByX(std::sync::atomic::AtomicUsize);
    impl DensitySampler for ByX {
        fn sample_value(
            &self,
            _: &mut SamplerContext,
            [x, y, _]: [i32; 3],
        ) -> Result<f32, horizon_core::density::SampleError> {
            assert_eq!(y, 0, "the level is read at y 0");
            self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            Ok(match x {
                1000 => f32::NAN,
                _ => x as f32 + 0.75,
            })
        }
    }

    /// Without the function the picker is the global picker; with it, a column
    /// whose level is above the sea level fills to that level, any other column
    /// and the lava below -54 stay as they were, and each column is read once.
    #[test]
    fn surface_fluid_raises_only_columns_above_the_sea_level() {
        let (water, lava, air) = (BlockStateId(1), BlockStateId(2), BlockStateId(0));
        let global = GlobalFluidPicker::new(63, water, lava, air);
        let plain = SurfaceFluidPicker::new(global, None);
        assert!(!plain.varies_by_column());
        let function = Arc::new(ByX::default());
        let raised =
            SurfaceFluidPicker::new(global, Some(function.clone() as Arc<dyn DensitySampler>));
        assert!(raised.varies_by_column());
        for x in [-200, 0, 62, 63, 64, 90, 1000] {
            for y in [-64, -55, -54, 0, 62, 63, 80, 91, 200] {
                for picker in [&plain, &raised] {
                    let want = global.compute([x, y, 7]);
                    let got = picker.compute([x, y, 7]);
                    if picker.varies_by_column() && x > 63 && x != 1000 && y >= -54 {
                        assert_eq!(got, FluidStatus { level: x, state: water }, "{x} {y}");
                    } else {
                        assert_eq!(got, want, "{x} {y}");
                    }
                }
            }
            assert_eq!(
                raised.raised_level([x, 7]),
                (x > 63 && x != 1000).then_some(x)
            );
        }
        assert_eq!(plain.raised_level([90, 7]), None);
        assert_eq!(function.0.load(std::sync::atomic::Ordering::Relaxed), 7);
        let status = raised.compute([90, 85, 7]);
        assert_eq!(status.at(85, air), water);
        assert_eq!(status.at(90, air), air);
    }
}
