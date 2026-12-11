use super::ModelProfile;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
};

const MODELS: &str = "ai-models.json";
const MAX_MODELS: usize = 32;

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModelHub {
    pub profiles: Vec<ModelProfile>,
    pub default_id: Option<String>,
    /// Optional per-task model; tasks without an entry use the default model.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub task_models: BTreeMap<AiTask, String>,
    /// Cumulative input + output tokens allowed per UTC month; `None` means unlimited.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_token_budget: Option<u64>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AiTask {
    Question,
    Translate,
    Extract,
}

impl ModelHub {
    pub fn load(root: &Path) -> io::Result<Self> {
        let path = root.join(MODELS);
        match fs::read(path) {
            Ok(bytes) if bytes.len() <= 256 * 1024 => {
                serde_json::from_slice(&bytes).map_err(|_| bad_config())
            }
            Ok(_) => Err(bad_config()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    pub fn upsert(&mut self, profile: ModelProfile, make_default: bool) -> io::Result<()> {
        check_id(&profile.id)?;
        profile
            .validate()
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidInput, error))?;
        let id = profile.id.clone();
        if let Some(saved) = self
            .profiles
            .iter_mut()
            .find(|saved| saved.id == profile.id)
        {
            *saved = profile;
        } else {
            if self.profiles.len() >= MAX_MODELS {
                return Err(bad_config());
            }
            self.profiles.push(profile);
        }
        if make_default || self.default_id.is_none() {
            self.default_id = Some(id);
        }
        Ok(())
    }

    /// Replaces task assignments and the monthly budget after validating both.
    pub fn set_preferences(
        &mut self,
        task_models: BTreeMap<AiTask, String>,
        monthly_token_budget: Option<u64>,
    ) -> io::Result<()> {
        if task_models
            .values()
            .any(|id| !self.profiles.iter().any(|profile| &profile.id == id))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "任务模型须选择已保存的模型配置。",
            ));
        }
        if monthly_token_budget
            .is_some_and(|budget| !(1..=super::MAX_MONTHLY_BUDGET).contains(&budget))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "每月 Token 预算须在 1 到 1,000,000,000 之间。",
            ));
        }
        self.task_models = task_models;
        self.monthly_token_budget = monthly_token_budget;
        Ok(())
    }

    /// The profile to use for a task: its assigned model, else the default.
    pub fn profile_for(&self, task: Option<AiTask>) -> Option<&ModelProfile> {
        let id = task
            .and_then(|task| self.task_models.get(&task))
            .or(self.default_id.as_ref())?;
        self.profiles.iter().find(|profile| &profile.id == id)
    }

    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        check_id(id)?;
        self.profiles.retain(|profile| profile.id != id);
        self.task_models.retain(|_, assigned| assigned != id);
        if self.default_id.as_deref() == Some(id) {
            self.default_id = self.profiles.first().map(|profile| profile.id.clone());
        }
        Ok(())
    }

    pub fn persist(&self, root: &Path) -> io::Result<()> {
        fs::create_dir_all(root)?;
        let mut draft = tempfile::NamedTempFile::new_in(root)?;
        let bytes = serde_json::to_vec_pretty(self).map_err(|_| bad_config())?;
        draft.write_all(&bytes)?;
        draft.as_file().sync_all()?;
        draft
            .persist(root.join(MODELS))
            .map_err(|error| error.error)?;
        crate::backup::sync_directory(root).map_err(io::Error::other)
    }
}

pub(crate) fn check_id(id: &str) -> io::Result<()> {
    if uuid::Uuid::parse_str(id).is_err() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "模型配置标识无效。",
        ));
    }
    Ok(())
}

fn bad_config() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "无法读取或保存模型配置。")
}
