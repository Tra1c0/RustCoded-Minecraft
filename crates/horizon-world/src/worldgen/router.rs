//! The eight terrain-router fields used by Java Edition 26.3, and Horizon's
//! optional per-column surface fluid level.
use super::{
    DecodeError, Object, climate::ClimateSampler, density::DensityRegistry, optional, required,
};
use horizon_core::density::{
    DensitySampler,
    graph::{CompileError, DensityCompiler, FunctionId},
};
use std::sync::Arc;

/// Declaration and compilation order: the six climate fields, surface, density.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum RouterField {
    Temperature,
    Vegetation,
    Continents,
    Erosion,
    Depth,
    Ridges,
    ChunkSurfaceLevel,
    FinalDensity,
}
impl RouterField {
    pub const ALL: [Self; 8] = [
        Self::Temperature,
        Self::Vegetation,
        Self::Continents,
        Self::Erosion,
        Self::Depth,
        Self::Ridges,
        Self::ChunkSurfaceLevel,
        Self::FinalDensity,
    ];
    pub const fn name(self) -> &'static str {
        match self {
            Self::Temperature => "temperature",
            Self::Vegetation => "vegetation",
            Self::Continents => "continents",
            Self::Erosion => "erosion",
            Self::Depth => "depth",
            Self::Ridges => "ridges",
            Self::ChunkSurfaceLevel => "chunk_surface_level",
            Self::FinalDensity => "final_density",
        }
    }
}

/// Root IDs belong to the registry graph used to decode this router.
#[derive(Clone, Copy, Debug)]
pub struct NoiseRouter {
    functions: [FunctionId; 8],
    /// [`Self::SURFACE_FLUID_LEVEL`], when the router has it.
    surface_fluid_level: Option<FunctionId>,
}
impl NoiseRouter {
    /// A Horizon extension, never in vanilla data: a density function of the
    /// column (sampled at y 0) giving the Y the global fluid fills up to there,
    /// where that is above the sea level. Absent, the fluid stops at the sea
    /// level as in vanilla. Documented in `docs/world-generation.md`.
    pub const SURFACE_FLUID_LEVEL: &'static str = "horizon:surface_fluid_level";
    /// Decode the router object itself. Noise settings, aquifer and material
    /// configuration are separate codecs and are not parsed by this method.
    /// Missing/null fields or any invalid root leave the registry unchanged.
    /// [`Self::SURFACE_FLUID_LEVEL`] may be missing or null.
    pub fn from_json(json: &str, registry: &mut DensityRegistry) -> Result<Self, DecodeError> {
        let object: Object = serde_json::from_str(json)?;
        let mut inputs = RouterField::ALL
            .iter()
            .map(|field| required(&object, field.name()).map(|raw| raw.get()))
            .collect::<Result<Vec<_>, _>>()?;
        let extension = optional(&object, Self::SURFACE_FLUID_LEVEL).map(|raw| raw.get());
        inputs.extend(extension);
        // One decode for every root, so a bad extension leaves the registry as it was too.
        let mut functions = registry.decode_functions(&inputs)?;
        let surface_fluid_level = extension.and_then(|_| functions.pop());
        let functions = functions
            .try_into()
            .map_err(|_| DecodeError::Field("router field count"))?;
        Ok(Self {
            functions,
            surface_fluid_level,
        })
    }
    pub fn function(self, field: RouterField) -> FunctionId {
        self.functions[field as usize]
    }
    /// The root of [`Self::SURFACE_FLUID_LEVEL`], if the router has one.
    pub fn surface_fluid_level(self) -> Option<FunctionId> {
        self.surface_fluid_level
    }
    /// One compiler owns the cache namespace for every router field. Existing
    /// compiler samplers and cache IDs are reused rather than reset per root.
    /// The extension compiles after the eight vanilla roots.
    pub fn compile(self, compiler: &mut DensityCompiler) -> Result<RouterSamplers, CompileError> {
        let samplers = self
            .functions
            .iter()
            .map(|id| compiler.get_sampler(*id))
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .expect("one sampler for each of eight router fields");
        let surface_fluid_level = self
            .surface_fluid_level
            .map(|id| compiler.get_sampler(id))
            .transpose()?;
        Ok(RouterSamplers {
            samplers,
            surface_fluid_level,
        })
    }
    /// Compile only the six climate roots, in vanilla's sampler-binding order.
    pub fn compile_climate(
        self,
        compiler: &mut DensityCompiler,
    ) -> Result<ClimateSampler, CompileError> {
        let samplers = self.functions[..6]
            .iter()
            .map(|id| compiler.get_sampler(*id))
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .expect("one sampler for each of six climate fields");
        Ok(ClimateSampler::new(samplers))
    }
}
#[derive(Debug)]
pub struct RouterSamplers {
    samplers: [Arc<dyn DensitySampler>; 8],
    surface_fluid_level: Option<Arc<dyn DensitySampler>>,
}
impl RouterSamplers {
    pub fn get(&self, field: RouterField) -> &Arc<dyn DensitySampler> {
        &self.samplers[field as usize]
    }
    /// [`NoiseRouter::SURFACE_FLUID_LEVEL`]'s sampler, if the router has one.
    pub fn surface_fluid_level(&self) -> Option<&Arc<dyn DensitySampler>> {
        self.surface_fluid_level.as_ref()
    }
    pub fn climate_sampler(&self) -> ClimateSampler {
        ClimateSampler::new(std::array::from_fn(|i| self.samplers[i].clone()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use horizon_core::density::SamplerContext;
    use std::collections::BTreeMap;

    #[test]
    fn roots_share_holder_cache_and_failed_router_leaves_graph_unchanged() {
        let mut registry = DensityRegistry::from_json(
            &BTreeMap::new(),
            &BTreeMap::from([(
                "minecraft:shared".into(),
                r#"{"type":"cache","input":{"type":"gradient","axis":"x","from_coordinate":0,"to_coordinate":16,"from_value":-1,"to_value":1}}"#.into(),
            )]),
        )
        .unwrap();
        let object: BTreeMap<_, _> = RouterField::ALL
            .iter()
            .map(|field| (field.name(), "minecraft:shared"))
            .collect();
        let json = serde_json::to_string(&object).unwrap();
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(123.0))
            .unwrap();
        let invalid = json
            .replace(
                "\"temperature\":\"minecraft:shared\"",
                "\"temperature\":123",
            )
            .replace(
                "\"final_density\":\"minecraft:shared\"",
                "\"final_density\":{\"type\":\"missing\"}",
            );
        assert!(NoiseRouter::from_json(&invalid, &mut registry).is_err());
        assert_eq!(registry.decode_functions(&["123"]).unwrap()[0], expected);
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        for field in RouterField::ALL {
            assert_eq!(
                router.function(field),
                registry.reference("minecraft:shared").unwrap()
            );
        }
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        assert_eq!(compiler.cache_count(), 1);
        let mut context = SamplerContext::cached();
        for field in RouterField::ALL {
            assert_eq!(
                samplers
                    .get(field)
                    .sample_value(&mut context, [4, 99, -32])
                    .unwrap(),
                -0.5
            );
        }
        assert!(router.surface_fluid_level().is_none());
        assert!(samplers.surface_fluid_level().is_none());
    }

    /// `horizon:surface_fluid_level` is optional: absent or null, the router is
    /// vanilla's; present, it is decoded with the other roots (a registered
    /// name or an inline function) and compiled after them; invalid, the whole
    /// router is refused and the registry is left as it was.
    #[test]
    fn surface_fluid_level_is_an_optional_extension() {
        let mut registry = DensityRegistry::from_json(
            &BTreeMap::new(),
            &BTreeMap::from([("minecraft:zero".into(), "0".into())]),
        )
        .unwrap();
        let vanilla: BTreeMap<_, _> = RouterField::ALL
            .iter()
            .map(|field| (field.name(), serde_json::json!("minecraft:zero")))
            .collect();
        let with = |level: serde_json::Value| {
            let mut object = vanilla.clone();
            object.insert(NoiseRouter::SURFACE_FLUID_LEVEL, level);
            serde_json::to_string(&object).unwrap()
        };
        let json = serde_json::to_string(&vanilla).unwrap();
        let router = NoiseRouter::from_json(&json, &mut registry).unwrap();
        assert!(router.surface_fluid_level().is_none());
        let null = with(serde_json::Value::Null);
        let router = NoiseRouter::from_json(&null, &mut registry).unwrap();
        assert!(router.surface_fluid_level().is_none());
        // A refused extension adds nothing: the next node gets the id it would have.
        let expected = registry
            .graph()
            .clone()
            .insert(horizon_core::density::graph::GraphNode::Constant(321.0))
            .unwrap();
        let invalid = with(serde_json::json!({"type": "missing"}));
        assert!(NoiseRouter::from_json(&invalid, &mut registry).is_err());
        assert_eq!(registry.decode_functions(&["321"]).unwrap()[0], expected);
        let named = with(serde_json::json!("minecraft:zero"));
        let router = NoiseRouter::from_json(&named, &mut registry).unwrap();
        assert_eq!(
            router.surface_fluid_level(),
            registry.reference("minecraft:zero")
        );
        let inline = with(serde_json::json!(80.5));
        let router = NoiseRouter::from_json(&inline, &mut registry).unwrap();
        assert!(router.surface_fluid_level().is_some());
        let mut compiler = DensityCompiler::new_seeded(registry.into_graph(), 0, false);
        let samplers = router.compile(&mut compiler).unwrap();
        let mut context = SamplerContext::cached();
        let level = samplers.surface_fluid_level().expect("compiled extension");
        assert_eq!(level.sample_value(&mut context, [5, 0, -9]).unwrap(), 80.5);
        assert_eq!(
            samplers
                .get(RouterField::FinalDensity)
                .sample_value(&mut context, [5, 0, -9])
                .unwrap(),
            0.0
        );
    }
}
