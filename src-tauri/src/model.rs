use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Metadata {
    pub title: String,
    pub authors: String,
    pub year: Option<i32>,
    pub publication: String,
    pub doi: String,
    pub abstract_text: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: i64,
    pub title: String,
    pub authors: String,
    pub year: Option<i32>,
    pub publication: String,
    pub favorite: bool,
    pub added_at: i64,
    pub attachment_count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    pub id: i64,
    pub filename: String,
    pub sha256: String,
    pub byte_size: i64,
    /// False while a synced reference waits for its PDF to be downloaded.
    pub available: bool,
}

#[derive(Debug, Serialize)]
pub struct Group {
    pub id: i64,
    pub name: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
pub struct Snapshot {
    pub items: Vec<Item>,
    pub collections: Vec<Group>,
    pub tags: Vec<Group>,
    pub total: i64,
    pub favorites: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub id: i64,
    pub metadata: Metadata,
    pub favorite: bool,
    pub added_at: i64,
    pub attachments: Vec<Attachment>,
    pub collections: Vec<Group>,
    pub tags: Vec<Group>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Area {
    All,
    Favorites,
    Collection { id: i64 },
    Tag { id: i64 },
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum GroupKind {
    Collection,
    Tag,
}

impl GroupKind {
    pub(crate) fn database_key(self) -> &'static str {
        match self {
            Self::Collection => "collection",
            Self::Tag => "tag",
        }
    }
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ImportStatus {
    Imported,
    Duplicate,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub item_id: i64,
    pub attachment_id: i64,
    pub status: ImportStatus,
}
