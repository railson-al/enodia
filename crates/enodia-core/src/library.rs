//! Use cases over the encrypted library: hosts, groups, identities, known
//! hosts, snippets and workspaces.

use std::{collections::HashMap, sync::Arc};

use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    Error, Result,
    domain::{
        Group, Host, HostDraft, Identity, IdentitySummary, KnownHost, RecordKind, Snippet,
        WorkspaceLayout, normalize_tags,
    },
    ports::{Change, Record, RecordRepository},
};

#[derive(Clone)]
pub struct Library {
    repo: Arc<dyn RecordRepository>,
    /// Serialises read-validate-write sequences (cycles, ordering, references).
    write: Arc<Mutex<()>>,
}

trait Entity: Serialize + DeserializeOwned {
    const KIND: RecordKind;
    fn id(&self) -> Uuid;
}

macro_rules! entity {
    ($($ty:ty => $kind:ident),* $(,)?) => {$(
        impl Entity for $ty {
            const KIND: RecordKind = RecordKind::$kind;
            fn id(&self) -> Uuid { self.id }
        }
    )*};
}
entity!(Host => Host, Group => Group, Identity => Identity, KnownHost => KnownHost,
        Snippet => Snippet, WorkspaceLayout => Workspace);

fn put<T: Entity>(value: &T) -> Result<Change> {
    let payload =
        serde_json::to_vec(value).map_err(|_| Error::internal("Could not encode the record."))?;
    Ok(Change::Put(Record {
        kind: T::KIND,
        id: value.id(),
        payload: Zeroizing::new(payload),
    }))
}

fn decode<T: Entity>(record: &Record) -> Result<T> {
    serde_json::from_slice(&record.payload)
        .map_err(|_| Error::storage("A stored record could not be read."))
}

impl Library {
    pub fn new(repo: Arc<dyn RecordRepository>) -> Self {
        Self {
            repo,
            write: Arc::default(),
        }
    }

    async fn all<T: Entity>(&self) -> Result<Vec<T>> {
        self.repo.list(T::KIND).await?.iter().map(decode).collect()
    }

    async fn find<T: Entity>(&self, id: Uuid) -> Result<Option<T>> {
        self.repo
            .get(T::KIND, id)
            .await?
            .as_ref()
            .map(decode)
            .transpose()
    }

    // Hosts

    pub async fn hosts(&self) -> Result<Vec<Host>> {
        let mut hosts: Vec<Host> = self.all().await?;
        hosts.sort_by(|a, b| (a.sort_order, &a.name, a.id).cmp(&(b.sort_order, &b.name, b.id)));
        Ok(hosts)
    }

    pub async fn host(&self, id: Uuid) -> Result<Host> {
        self.find(id).await?.ok_or_else(|| Error::not_found("Host"))
    }

    pub async fn save_host(&self, draft: HostDraft) -> Result<Host> {
        let _guard = self.write.lock().await;
        let hosts = self.hosts().await?;
        let order = draft
            .id
            .and_then(|id| hosts.iter().find(|h| h.id == id))
            .map_or_else(
                || hosts.iter().map(|h| h.sort_order).max().unwrap_or(-1) + 1,
                |h| h.sort_order,
            );
        let host = draft.validate(order)?;
        if let Some(id) = host.group_id
            && self.find::<Group>(id).await?.is_none()
        {
            return Err(Error::not_found("Group"));
        }
        if let Some(id) = host.identity_id
            && self.find::<Identity>(id).await?.is_none()
        {
            return Err(Error::not_found("Identity"));
        }
        self.repo.commit(vec![put(&host)?]).await?;
        Ok(host)
    }

    /// Saves many hosts in one transaction (OpenSSH import).
    pub async fn import_hosts(&self, drafts: Vec<HostDraft>) -> Result<Vec<Host>> {
        let _guard = self.write.lock().await;
        let next = self
            .hosts()
            .await?
            .iter()
            .map(|h| h.sort_order)
            .max()
            .unwrap_or(-1)
            + 1;
        let hosts = drafts
            .into_iter()
            .zip(next..)
            .map(|(draft, order)| HostDraft { id: None, ..draft }.validate(order))
            .collect::<Result<Vec<_>>>()?;
        self.repo
            .commit(hosts.iter().map(put).collect::<Result<_>>()?)
            .await?;
        Ok(hosts)
    }

    pub async fn duplicate_host(&self, id: Uuid) -> Result<Host> {
        let host = self.host(id).await?;
        self.save_host(HostDraft {
            id: None,
            name: format!("{} copy", host.name),
            address: host.address,
            port: host.port,
            username: host.username,
            identity_id: host.identity_id,
            group_id: host.group_id,
            tags: host.tags,
            notes: host.notes,
            session_mode: host.session_mode,
            environment: host.environment,
            icon: host.icon,
            color: host.color,
        })
        .await
    }

    pub async fn delete_host(&self, id: Uuid) -> Result<()> {
        self.host(id).await?;
        self.delete(RecordKind::Host, id).await
    }

    /// Persists the given order; `group_id` moves every listed host there.
    pub async fn arrange_hosts(&self, group_id: Option<Uuid>, ordered: Vec<Uuid>) -> Result<()> {
        let _guard = self.write.lock().await;
        if let Some(id) = group_id
            && self.find::<Group>(id).await?.is_none()
        {
            return Err(Error::not_found("Group"));
        }
        let mut by_id: HashMap<Uuid, Host> =
            self.hosts().await?.into_iter().map(|h| (h.id, h)).collect();
        let mut changes = Vec::new();
        for (id, order) in ordered.into_iter().zip(0..) {
            let mut host = by_id.remove(&id).ok_or_else(|| Error::not_found("Host"))?;
            if host.sort_order != order || host.group_id != group_id {
                host.sort_order = order;
                host.group_id = group_id;
                changes.push(put(&host)?);
            }
        }
        self.repo.commit(changes).await
    }

    // Groups

    pub async fn groups(&self) -> Result<Vec<Group>> {
        let mut groups: Vec<Group> = self.all().await?;
        groups.sort_by(|a, b| (a.sort_order, &a.name, a.id).cmp(&(b.sort_order, &b.name, b.id)));
        // Two devices can each make a valid move that together form a cycle.
        // Break it deterministically so the tree always renders.
        let parents: HashMap<Uuid, Option<Uuid>> =
            groups.iter().map(|g| (g.id, g.parent_id)).collect();
        for group in &mut groups {
            if group.parent_id.is_some_and(|p| !parents.contains_key(&p))
                || in_cycle(group.id, &parents)
            {
                group.parent_id = None;
            }
        }
        Ok(groups)
    }

    pub async fn save_group(&self, mut group: Group) -> Result<Group> {
        let _guard = self.write.lock().await;
        group.name = group.name.trim().to_owned();
        group.validate()?;
        let mut parents: HashMap<Uuid, Option<Uuid>> = self
            .groups()
            .await?
            .iter()
            .map(|g| (g.id, g.parent_id))
            .collect();
        if group.parent_id.is_some_and(|p| !parents.contains_key(&p)) {
            return Err(Error::not_found("Parent group"));
        }
        parents.insert(group.id, group.parent_id);
        if in_cycle(group.id, &parents) {
            return Err(Error::invalid("A group cannot be moved into itself."));
        }
        self.repo.commit(vec![put(&group)?]).await?;
        Ok(group)
    }

    /// Removes a group. Children and hosts move to its parent unless
    /// `delete_hosts` is set, which removes the whole subtree.
    pub async fn delete_group(&self, id: Uuid, delete_hosts: bool) -> Result<()> {
        let _guard = self.write.lock().await;
        let groups = self.groups().await?;
        let target = groups
            .iter()
            .find(|g| g.id == id)
            .ok_or_else(|| Error::not_found("Group"))?;
        let mut changes = Vec::new();
        if delete_hosts {
            let mut doomed = vec![id];
            let mut next = 0;
            while let Some(&current) = doomed.get(next) {
                doomed.extend(
                    groups
                        .iter()
                        .filter(|g| g.parent_id == Some(current))
                        .map(|g| g.id),
                );
                next += 1;
            }
            for host in self.hosts().await? {
                if host.group_id.is_some_and(|g| doomed.contains(&g)) {
                    changes.push(Change::Delete {
                        kind: RecordKind::Host,
                        id: host.id,
                    });
                }
            }
            changes.extend(doomed.into_iter().map(|id| Change::Delete {
                kind: RecordKind::Group,
                id,
            }));
        } else {
            for mut child in groups.iter().filter(|g| g.parent_id == Some(id)).cloned() {
                child.parent_id = target.parent_id;
                changes.push(put(&child)?);
            }
            for mut host in self.hosts().await? {
                if host.group_id == Some(id) {
                    host.group_id = target.parent_id;
                    changes.push(put(&host)?);
                }
            }
            changes.push(Change::Delete {
                kind: RecordKind::Group,
                id,
            });
        }
        self.repo.commit(changes).await
    }

    // Identities

    pub async fn identities(&self) -> Result<Vec<IdentitySummary>> {
        let hosts = self.hosts().await?;
        let mut out: Vec<_> = self
            .all::<Identity>()
            .await?
            .iter()
            .map(|i| i.summary(hosts.iter().filter(|h| h.identity_id == Some(i.id)).count()))
            .collect();
        out.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        Ok(out)
    }

    pub async fn identity(&self, id: Uuid) -> Result<Identity> {
        self.find(id)
            .await?
            .ok_or_else(|| Error::not_found("Identity"))
    }

    pub async fn save_identity(&self, mut identity: Identity) -> Result<IdentitySummary> {
        let _guard = self.write.lock().await;
        identity.name = identity.name.trim().to_owned();
        if identity.name.is_empty() || identity.name.len() > 200 {
            return Err(Error::invalid("Enter an identity name."));
        }
        self.repo.commit(vec![put(&identity)?]).await?;
        Ok(identity.summary(0))
    }

    /// Hosts using the identity are kept and lose the reference.
    pub async fn delete_identity(&self, id: Uuid) -> Result<()> {
        let _guard = self.write.lock().await;
        self.identity(id).await?;
        let mut changes = vec![Change::Delete {
            kind: RecordKind::Identity,
            id,
        }];
        for mut host in self.hosts().await? {
            if host.identity_id == Some(id) {
                host.identity_id = None;
                changes.push(put(&host)?);
            }
        }
        self.repo.commit(changes).await
    }

    // Known hosts

    pub async fn known_hosts(&self) -> Result<Vec<KnownHost>> {
        let mut out: Vec<KnownHost> = self.all().await?;
        out.sort_by(|a, b| (&a.address, a.port).cmp(&(&b.address, b.port)));
        Ok(out)
    }

    pub async fn known_host(&self, address: &str, port: u16) -> Result<Option<KnownHost>> {
        self.find(KnownHost::id_for(address, port)).await
    }

    pub async fn trust_host(&self, mut known: KnownHost) -> Result<()> {
        known.id = KnownHost::id_for(&known.address, known.port);
        self.repo.commit(vec![put(&known)?]).await
    }

    pub async fn forget_known_host(&self, id: Uuid) -> Result<()> {
        self.delete(RecordKind::KnownHost, id).await
    }

    // Snippets

    pub async fn snippets(&self) -> Result<Vec<Snippet>> {
        let mut out: Vec<Snippet> = self.all().await?;
        out.sort_by_key(|s| (s.title.to_lowercase(), s.id));
        Ok(out)
    }

    pub async fn save_snippet(&self, mut snippet: Snippet) -> Result<Snippet> {
        snippet.validate()?;
        snippet.tags = normalize_tags(snippet.tags)?;
        self.repo.commit(vec![put(&snippet)?]).await?;
        Ok(snippet)
    }

    pub async fn delete_snippet(&self, id: Uuid) -> Result<()> {
        self.delete(RecordKind::Snippet, id).await
    }

    // Workspaces

    pub async fn workspaces(&self) -> Result<Vec<WorkspaceLayout>> {
        let mut out: Vec<WorkspaceLayout> = self.all().await?;
        out.sort_by(|a, b| (&a.name, a.id).cmp(&(&b.name, b.id)));
        Ok(out)
    }

    pub async fn save_workspace(&self, layout: WorkspaceLayout) -> Result<()> {
        if layout.name.trim().is_empty() {
            return Err(Error::invalid("Enter a workspace name."));
        }
        self.repo.commit(vec![put(&layout)?]).await
    }

    pub async fn delete_workspace(&self, id: Uuid) -> Result<()> {
        self.delete(RecordKind::Workspace, id).await
    }

    async fn delete(&self, kind: RecordKind, id: Uuid) -> Result<()> {
        self.repo.commit(vec![Change::Delete { kind, id }]).await
    }
}

/// Whether following parents from `start` comes back to `start`.
fn in_cycle(start: Uuid, parents: &HashMap<Uuid, Option<Uuid>>) -> bool {
    let mut current = parents.get(&start).copied().flatten();
    for _ in 0..=parents.len() {
        match current {
            Some(id) if id == start => return true,
            Some(id) => current = parents.get(&id).copied().flatten(),
            None => return false,
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ErrorCode, domain::Credential};
    use async_trait::async_trait;

    #[derive(Default)]
    struct Memory(Mutex<HashMap<(RecordKind, Uuid), Vec<u8>>>);

    #[async_trait]
    impl RecordRepository for Memory {
        async fn list(&self, kind: RecordKind) -> Result<Vec<Record>> {
            let map = self.0.lock().await;
            Ok(map
                .iter()
                .filter(|((k, _), _)| *k == kind)
                .map(|((_, id), p)| Record {
                    kind,
                    id: *id,
                    payload: Zeroizing::new(p.clone()),
                })
                .collect())
        }
        async fn get(&self, kind: RecordKind, id: Uuid) -> Result<Option<Record>> {
            let map = self.0.lock().await;
            Ok(map.get(&(kind, id)).map(|p| Record {
                kind,
                id,
                payload: Zeroizing::new(p.clone()),
            }))
        }
        async fn commit(&self, changes: Vec<Change>) -> Result<()> {
            let mut map = self.0.lock().await;
            for change in changes {
                match change {
                    Change::Put(r) => map.insert((r.kind, r.id), r.payload.to_vec()),
                    Change::Delete { kind, id } => map.remove(&(kind, id)),
                };
            }
            Ok(())
        }
    }

    fn library() -> Library {
        Library::new(Arc::new(Memory::default()))
    }

    fn draft(name: &str, group_id: Option<Uuid>) -> HostDraft {
        HostDraft {
            id: None,
            name: name.into(),
            address: "example.com".into(),
            port: 22,
            username: "root".into(),
            identity_id: None,
            group_id,
            tags: vec![],
            notes: String::new(),
            session_mode: Default::default(),
            environment: Default::default(),
            icon: None,
            color: None,
        }
    }

    fn group(name: &str, parent_id: Option<Uuid>) -> Group {
        Group {
            id: Uuid::new_v4(),
            name: name.into(),
            parent_id,
            sort_order: 0,
        }
    }

    #[tokio::test]
    async fn group_cycles_are_rejected() {
        let lib = library();
        let a = lib.save_group(group("a", None)).await.unwrap();
        let b = lib.save_group(group("b", Some(a.id))).await.unwrap();
        let c = lib.save_group(group("c", Some(b.id))).await.unwrap();
        let err = lib
            .save_group(Group {
                parent_id: Some(c.id),
                ..a.clone()
            })
            .await;
        assert_eq!(err.unwrap_err().code, ErrorCode::InvalidInput);
        assert!(
            lib.save_group(Group {
                parent_id: Some(a.id),
                ..a
            })
            .await
            .is_err()
        );
    }

    #[tokio::test]
    async fn deleting_a_group_keeps_hosts_by_default() {
        let lib = library();
        let a = lib.save_group(group("a", None)).await.unwrap();
        let b = lib.save_group(group("b", Some(a.id))).await.unwrap();
        let h = lib.save_host(draft("h", Some(b.id))).await.unwrap();
        lib.delete_group(b.id, false).await.unwrap();
        assert_eq!(lib.host(h.id).await.unwrap().group_id, Some(a.id));
        lib.delete_group(a.id, true).await.unwrap();
        assert!(lib.hosts().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn order_persists_and_updates_keep_it() {
        let lib = library();
        let a = lib.save_host(draft("a", None)).await.unwrap();
        let b = lib.save_host(draft("b", None)).await.unwrap();
        lib.arrange_hosts(None, vec![b.id, a.id]).await.unwrap();
        lib.save_host(HostDraft {
            id: Some(b.id),
            ..draft("z", None)
        })
        .await
        .unwrap();
        let names: Vec<_> = lib
            .hosts()
            .await
            .unwrap()
            .into_iter()
            .map(|h| h.name)
            .collect();
        assert_eq!(names, ["z", "a"]);
    }

    #[tokio::test]
    async fn deleting_an_identity_unlinks_hosts() {
        let lib = library();
        let id = Uuid::new_v4();
        let credential = Credential::Password {
            password: "p".into(),
        };
        lib.save_identity(Identity {
            id,
            name: "i".into(),
            credential,
        })
        .await
        .unwrap();
        let host = HostDraft {
            identity_id: Some(id),
            ..draft("h", None)
        };
        let host = lib.save_host(host).await.unwrap();
        assert_eq!(lib.identities().await.unwrap()[0].host_count, 1);
        lib.delete_identity(id).await.unwrap();
        assert_eq!(lib.host(host.id).await.unwrap().identity_id, None);
    }
}
