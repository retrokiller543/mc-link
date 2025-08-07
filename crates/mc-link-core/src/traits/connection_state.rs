/// Marker trait for connection states
pub trait ConnectionState: Send + Sync + 'static {}

/// Connection state indicating the connector is disconnected
#[derive(Debug, Clone, Copy)]
pub struct Disconnected;
impl ConnectionState for Disconnected {}

/// Connection state indicating the connector is connected
#[derive(Debug, Clone, Copy)]
pub struct Connected;
impl ConnectionState for Connected {}
