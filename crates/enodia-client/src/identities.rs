use enodia_core::{
    Error, Result,
    domain::{Credential, Identity, IdentitySummary},
};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Client, ClientEvent};

impl Client {
    pub async fn generate_key(&self, name: String) -> Result<IdentitySummary> {
        self.add_identity(name.clone(), enodia_ssh::keys::generate(&name)?)
            .await
    }

    pub async fn import_key(
        &self,
        name: String,
        private_key: Zeroizing<String>,
        passphrase: Option<Zeroizing<String>>,
    ) -> Result<IdentitySummary> {
        // Passphrase-protected keys run a slow KDF.
        let credential = tokio::task::spawn_blocking(move || {
            enodia_ssh::keys::import(&private_key, passphrase.as_ref().map(|p| p.as_str()))
        })
        .await
        .map_err(|_| Error::internal("The key could not be imported."))??;
        self.add_identity(name, credential).await
    }

    pub async fn add_password(
        &self,
        name: String,
        password: Zeroizing<String>,
    ) -> Result<IdentitySummary> {
        if password.is_empty() {
            return Err(Error::invalid("Enter a password."));
        }
        self.add_identity(
            name,
            Credential::Password {
                password: password.to_string(),
            },
        )
        .await
    }

    async fn add_identity(&self, name: String, credential: Credential) -> Result<IdentitySummary> {
        let identity = Identity {
            id: Uuid::new_v4(),
            name,
            credential,
        };
        let summary = self.library().save_identity(identity).await?;
        self.emit(ClientEvent::LibraryChanged);
        Ok(summary)
    }

    pub async fn rename_identity(&self, id: Uuid, name: String) -> Result<()> {
        let mut identity = self.library().identity(id).await?;
        identity.name = name;
        self.library().save_identity(identity).await?;
        self.emit(ClientEvent::LibraryChanged);
        Ok(())
    }

    /// The private key as stored, after the user proves presence. A key that
    /// was imported with a passphrase is still protected by it.
    pub async fn export_private_key(
        &self,
        id: Uuid,
        password: Option<Zeroizing<String>>,
    ) -> Result<Zeroizing<String>> {
        self.reauthenticate(password).await?;
        match &self.library().identity(id).await?.credential {
            Credential::Key { private_key, .. } => Ok(Zeroizing::new(private_key.clone())),
            Credential::Password { .. } => Err(Error::invalid("This identity has no key.")),
        }
    }
}
