#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    MacOs,
}

impl Platform {
    pub fn as_str(self) -> &'static str {
        match self {
            Platform::Windows => "windows",
            Platform::Linux => "linux",
            Platform::MacOs => "macos",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerSource {
    Battery,
    Ac,
    Unknown,
}

#[derive(Debug, Clone, Default)]
pub struct BatteryInfo {
    pub present: bool,
    pub capacity_percent: Option<u8>,
    pub design_capacity_wh: Option<f64>,
    pub full_capacity_wh: Option<f64>,
}

impl BatteryInfo {
    pub fn health_percent(&self) -> Option<u8> {
        match (self.design_capacity_wh, self.full_capacity_wh) {
            (Some(design), Some(full)) if design > 0.0 => {
                let health = (full / design) * 100.0;
                Some(health.clamp(0.0, 100.0) as u8)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SystemFacts {
    pub platform: Platform,
    pub power_source: PowerSource,
    pub battery: Option<BatteryInfo>,
    pub power_scheme: Option<String>,
    pub cpu_governor: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RiskLevel {
    Safe,
    Moderate,
}

impl RiskLevel {
    pub fn as_str(self) -> &'static str {
        match self {
            RiskLevel::Safe => "safe",
            RiskLevel::Moderate => "moderate",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Setting {
    pub key: String,
    pub value: String,
    pub revert: String,
}

#[derive(Debug, Clone)]
pub struct Action {
    pub id: String,
    pub title: String,
    pub description: String,
    pub risk: RiskLevel,
    pub reversible: bool,
    pub settings: Vec<Setting>,
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub actions: Vec<Action>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.actions.is_empty()
    }

    pub fn reversible_count(&self) -> usize {
        self.actions.iter().filter(|action| action.reversible).count()
    }
}