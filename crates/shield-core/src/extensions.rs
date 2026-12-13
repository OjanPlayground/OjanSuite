use crate::models::ProtectionMode;

/// Tier 2 pluggable trait for Apple EndpointSecurity.framework (requires signed System Extension).
pub trait EndpointSecurityProvider: Send + Sync {
    fn mode(&self) -> ProtectionMode;
    fn is_system_extension_installed(&self) -> bool;
    fn status_summary_id(&self) -> String;
}

/// Tier 2 pluggable trait for Apple NetworkExtension.framework packet firewall.
pub trait NetworkFilterProvider: Send + Sync {
    fn mode(&self) -> ProtectionMode;
    fn is_filter_enabled(&self) -> bool;
}

/// Tier 2 pluggable trait for WireGuard (`boringtun`) VPN tunnel integration.
pub trait VpnTunnelProvider: Send + Sync {
    fn is_connected(&self) -> bool;
    fn tunnel_name(&self) -> Option<String>;
}

/// Default Tier 1 User-Space implementation (runs immediately without paid Apple entitlements).
pub struct UserSpaceSecurityProvider;

impl EndpointSecurityProvider for UserSpaceSecurityProvider {
    fn mode(&self) -> ProtectionMode {
        ProtectionMode::UserSpaceMonitor
    }

    fn is_system_extension_installed(&self) -> bool {
        false
    }

    fn status_summary_id(&self) -> String {
        "Mode User-Space Monitor (FSEvents + Canary + YARA Rules). Siap di-upgrade ke Apple EndpointSecurity System Extension.".to_string()
    }
}
