use bruhs_models::delivery::{
    DeliveryOverrides, DeliveryPreferences, GuideModel, MergeMethod, SetDeliveryPreference,
    WriterModel, WritingStyle,
};
use bruhs_peel::chat::CodeHost;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};

/// A delivery host and worktree registry that answer after a local
/// server's start-up delay, as the desktop's do on a cold launch.
pub struct Fixture;

const LATENCY: Duration = Duration::from_secs(4);

fn preferences() -> DeliveryPreferences {
    DeliveryPreferences {
        review_guides_enabled: false,
        review_guide_model: GuideModel::Writer,
        review_guide_instructions: String::new(),
        writer_model: WriterModel::TextGeneration,
        writing_style: WritingStyle::Repository,
        writer_instructions: String::new(),
        merge_method: MergeMethod::Squash,
        follow_templates: true,
        remove_agent_credits: false,
        overrides: DeliveryOverrides::default(),
    }
}

impl CodeHost for Fixture {
    fn create_project_folder(&self, path: &Path, home: &Path) -> Result<PathBuf, String> {
        assert!(path.starts_with(home));
        assert!(path
            .parent()
            .expect("creation parent")
            .join("desktop.json")
            .is_file());
        std::fs::create_dir(path).map_err(|error| error.to_string())?;
        Ok(path.to_owned())
    }

    fn clone_project(&self, base: &Path, remote: &str, grouped: bool) -> Result<PathBuf, String> {
        assert!(grouped);
        assert!(base.join("desktop.json").exists());
        if remote != "https://example.invalid/team/garden.git" {
            return Err("Check the repository address.".into());
        }
        let result = base.join("example.invalid/team/garden");
        std::fs::create_dir_all(&result).expect("synthetic folder");
        Ok(result)
    }

    fn delivery(&self) -> Result<DeliveryPreferences, String> {
        std::thread::sleep(LATENCY);
        Ok(preferences())
    }

    fn set_delivery(&self, _: SetDeliveryPreference) -> Result<DeliveryPreferences, String> {
        Ok(preferences())
    }

    fn worktree_folder(&self) -> Result<PathBuf, String> {
        std::thread::sleep(LATENCY);
        Ok(std::env::temp_dir().join("bruhs-worktrees"))
    }

    fn choose_worktree_folder(&self, folder: &Path) -> Result<PathBuf, String> {
        Ok(folder.to_owned())
    }

    fn background_paused(&self) -> bool {
        false
    }

    fn fetch_checkout(&self, _: &Path) -> Result<bool, String> {
        Ok(false)
    }

    fn fast_forward_checkout(&self, _: &Path) -> Result<bool, String> {
        Ok(false)
    }
}
