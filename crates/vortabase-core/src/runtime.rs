#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeMode {
    Starter,
    Cluster,
    Cloud,
}

impl RuntimeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            RuntimeMode::Starter => "starter",
            RuntimeMode::Cluster => "cluster",
            RuntimeMode::Cloud => "cloud",
        }
    }
}
