//! Network I/O for OfflineGloss. `offlinegloss-core` never touches the network;
//! everything that does lives here (constitution principle II).

pub mod catalog_fetch;
pub mod download;
