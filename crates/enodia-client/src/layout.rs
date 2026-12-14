use enodia_core::{Error, Result, domain::WorkspaceLayout};

use crate::Client;

const SETTING: &str = "last_layout";
const CONTEXT: &str = "enodia/setting/v1/last_layout";

impl Client {
    /// Remembers the open tabs of this device. Sealed, because it names hosts,
    /// and kept out of the library, because it must not sync.
    pub async fn save_layout(&self, layout: &WorkspaceLayout) -> Result<()> {
        let plain = serde_json::to_vec(layout)
            .map_err(|_| Error::internal("Could not encode the layout."))?;
        let sealed = self.inner.vault.seal(CONTEXT, &plain)?;
        self.inner.store.set_setting(SETTING, &sealed).await
    }

    pub async fn load_layout(&self) -> Result<Option<WorkspaceLayout>> {
        let Some(sealed) = self.inner.store.setting(SETTING).await? else {
            return Ok(None);
        };
        let plain = self.inner.vault.open(CONTEXT, &sealed)?;
        Ok(serde_json::from_slice(&plain).ok())
    }
}
