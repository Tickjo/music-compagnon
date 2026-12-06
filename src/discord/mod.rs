pub mod ipc;
pub mod presence;
pub mod template;

pub use template::LineTemplates;
pub use presence::{LyricsAt, PresenceData, Presenter, PresenterPool};

use crate::state::Hub;
use std::sync::Arc;

/// Démarre une connexion au service Discord réel (IPC vers Discord Desktop), avec reconnexion automatique.
pub fn start(hub: Arc<Hub>, client_id: String, activity_type: u8) -> Presenter {
    let connector: presence::Connector = Arc::new(move || {
        let id = client_id.clone();
        Box::pin(async move { ipc::connect(&id).await })
    });
    presence::spawn(hub, connector, activity_type)
}
