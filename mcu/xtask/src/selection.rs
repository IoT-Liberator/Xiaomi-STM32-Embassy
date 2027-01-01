//! Product selection distinguishes linked firmware from an observed appliance
//! whose driver and loader evidence supports probes alone.
use anyhow::{Result, bail};
use purifier_profiles::Target;

pub enum Product {
    Purifier(Target),
    Fan(&'static fan::products::ProductSpec),
    Humidifier(&'static humidifier::products::ProductSpec),
}

impl Product {
    pub fn select(id: &str) -> Result<Self> {
        if let Ok(target) = id.parse() {
            return Ok(Self::Purifier(target));
        }
        if let Some(&fan) = fan::products::ALL.iter().find(|p| p.identity.id == id) {
            return Ok(Self::Fan(fan));
        }
        if let Some(&humidifier) = humidifier::products::ALL
            .iter()
            .find(|p| p.identity.id == id)
        {
            return Ok(Self::Humidifier(humidifier));
        }
        bail!("unknown product {id}")
    }

    pub fn native(self) -> Result<Target> {
        let id = match self {
            Self::Purifier(target) => return Ok(target),
            Self::Fan(spec) => spec.identity.id,
            Self::Humidifier(spec) => spec.identity.id,
        };
        bail!("{id} has a probe specification only, with no native firmware contract")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_product_with_a_native_contract_can_select_a_build() {
        for target in Target::all() {
            assert_eq!(
                Product::select(target.id()).unwrap().native().unwrap(),
                target
            );
        }
        for spec in fan::products::ALL {
            assert!(Product::select(spec.identity.id).unwrap().native().is_err());
        }
        for spec in humidifier::products::ALL {
            assert!(Product::select(spec.identity.id).unwrap().native().is_err());
        }
        assert!(Product::select("unknown").is_err());
    }
}
