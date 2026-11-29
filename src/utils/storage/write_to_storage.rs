use crate::utils::copy_file_utils::get_composer_directory;
use crate::utils::storage::models::PersistedApplication;
use anyhow::anyhow;
use anyhow::Context;

use crate::utils::storage::read_from::get_all_from_storage;
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read};
use std::path::PathBuf;

pub fn append_to_storage(application: &PersistedApplication) -> anyhow::Result<()> {
    let composer_directory = get_composer_directory()?;
    let composer_json_config_dir: PathBuf = composer_directory.join("config.json");

    // Create ~/.composer/config.json if it doesn't exist
    if !composer_json_config_dir.exists() {
        fs::create_dir_all(&composer_directory)
            .with_context(|| format!("Could not create directory '{:?}'", composer_directory))?;
        File::create(&composer_json_config_dir)
            .with_context(|| format!("Could not create file '{:?}'", composer_json_config_dir))?;
    }

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&composer_json_config_dir)
        .with_context(|| format!("Could not open file '{:?}'", composer_json_config_dir))?;

    let mut reader = BufReader::new(file);
    let mut contents = String::new();
    reader.read_to_string(&mut contents)?;
    let mut applications: Vec<PersistedApplication> = if contents.trim().is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&contents).with_context(|| {
            "Could not parse ~/.composer/config.json. Is it valid json?".to_string()
        })?
    };

    let id = &application.id;
    applications.retain(|a| a.id != *id);
    applications.push(application.clone());

    let writer = BufWriter::new(
        File::create(&composer_json_config_dir)
            .with_context(|| format!("Could not create file '{:?}'", composer_json_config_dir))?,
    );
    serde_json::to_writer(writer, &applications)?;

    Ok(())
}

pub fn delete_application_by_id(id: &str) -> anyhow::Result<()> {
    let applications = get_all_from_storage()?;
    let mut found = false;
    let new_applications: Vec<PersistedApplication> = applications
        .into_iter()
        .filter_map(|application| {
            if application.id == id {
                found = true;
                None
            } else {
                Some(application)
            }
        })
        .collect();
    if found {
        let composer_directory = get_composer_directory()?;
        let composer_json_config_dir: PathBuf = composer_directory.join("config.json");
        let file = OpenOptions::new()
            .write(true)
            .truncate(true)
            .open(&composer_json_config_dir)
            .with_context(|| format!("Could not open file '{:?}'", composer_json_config_dir))?;
        let writer = BufWriter::new(file);
        serde_json::to_writer(writer, &new_applications)
            .with_context(|| "Could not serialize JSON to config.json")?;
        let app_directory = composer_directory.join(id);
        if app_directory.exists() {
            fs::remove_dir_all(app_directory)?;
        }
        Ok(())
    } else {
        Err(anyhow!(
            "Application with id '{}' not found, could not delete. Does it exist?",
            id
        ))
    }
}

#[cfg(test)]
mod tests {
    use crate::utils::load_values::MergeOptions;
    use crate::utils::storage::models::{ApplicationState, PersistedApplication};
    use crate::utils::storage::read_from::{get_application_by_id, if_application_exists};
    use crate::utils::storage::write_to_storage::{append_to_storage, delete_application_by_id};
    use crate::utils::test_utils::{
        backup_composer_config, create_file_with_contents, move_file_if_exists,
    };

    use serial_test::serial;

    #[test]
    #[serial]
    fn test_write_to_storage_sunny_day() -> anyhow::Result<()> {
        let id = "sunny_day_storage";
        let app = PersistedApplication {
            id: id.to_string(),
            version: "123".to_string(),
            timestamp: 0,
            state: ApplicationState::Starting,
            app_name: id.to_string(),
            compose_path: id.to_string(),
            value_files: vec!["123".to_string(), "abc".to_string()],
            merge_options: MergeOptions::default(),
        };
        // Append the app to storage
        append_to_storage(&app)?;
        // Check if app exists
        let app_exist = if_application_exists(id);
        // Get the app, but don't fail immediately
        let retrieved_app_result = get_application_by_id(id);
        // Clean up before the assert in case it fails
        // This might fail but we tried
        let _ = delete_application_by_id(id);
        // Assert that the app serialised and de-serialised correctly
        assert!(app_exist);
        // Assert that the app retrieved from storage is correct
        let retrieved_app = retrieved_app_result?;
        assert_eq!(app, retrieved_app);
        Ok(())
    }

    #[test]
    #[serial]
    fn test_write_to_storage_invalid_config_json() -> anyhow::Result<()> {
        let id = "storage_invalid_config_json";
        let app = PersistedApplication {
            id: id.to_string(),
            version: "123".to_string(),
            timestamp: 0,
            state: ApplicationState::Starting,
            app_name: id.to_string(),
            compose_path: id.to_string(),
            value_files: vec![],
            merge_options: MergeOptions::default(),
        };
        // Backup config.json
        let (composer_json_config, composer_json_config_backup) = backup_composer_config()?;
        // Write invalid config to the config.json
        create_file_with_contents(&composer_json_config, "invalid")?;
        // try to append the app to storage, should fail.
        let err = append_to_storage(&app).unwrap_err();
        let actual_err = err.to_string();
        let expected_err = "Could not parse ~/.composer/config.json. Is it valid json?".to_string();
        // Before we assert restore previous config file
        move_file_if_exists(&composer_json_config_backup, &composer_json_config)?;
        // Assert the error string is correct
        assert_eq!(expected_err, actual_err);
        // Assert the app hasn't been created
        assert!(!if_application_exists(id));
        Ok(())
    }

    #[test]
    #[serial]
    fn test_delete_sunny_day() -> anyhow::Result<()> {
        let id = "delete_sunny_day";
        let app = PersistedApplication {
            id: id.to_string(),
            version: "123".to_string(),
            timestamp: 0,
            state: ApplicationState::Starting,
            app_name: id.to_string(),
            compose_path: id.to_string(),
            value_files: vec![],
            merge_options: MergeOptions::default(),
        };
        // Append the app to storage
        append_to_storage(&app)?;
        // Delete the app
        delete_application_by_id(id)?;
        // Check if app exists
        let app_exist = if_application_exists(id);
        // Assert that the app serialised and de-serialised correctly
        assert!(!app_exist);
        Ok(())
    }

    #[test]
    #[serial]
    fn test_delete_removes_app_directory() -> anyhow::Result<()> {
        use crate::utils::copy_file_utils::get_composer_directory;
        use crate::utils::test_utils::ComposerHomeGuard;
        let _home = ComposerHomeGuard::new()?;
        let id = "delete_removes_app_directory";
        let app = PersistedApplication {
            id: id.to_string(),
            version: "123".to_string(),
            timestamp: 0,
            state: ApplicationState::Starting,
            app_name: id.to_string(),
            compose_path: id.to_string(),
            value_files: vec![],
            merge_options: MergeOptions::default(),
        };
        append_to_storage(&app)?;
        // Create the per-app directory that delete should clean up
        let app_directory = get_composer_directory()?.join(id);
        std::fs::create_dir_all(&app_directory)?;
        delete_application_by_id(id)?;
        assert!(!app_directory.exists());
        assert!(!if_application_exists(id));
        Ok(())
    }

    fn test_app(id: &str, version: &str) -> PersistedApplication {
        PersistedApplication {
            id: id.to_string(),
            version: version.to_string(),
            timestamp: 0,
            state: ApplicationState::Starting,
            app_name: id.to_string(),
            compose_path: id.to_string(),
            value_files: vec![],
            merge_options: MergeOptions::default(),
        }
    }

    #[test]
    #[serial]
    fn test_append_replaces_entry_with_same_id() -> anyhow::Result<()> {
        use crate::utils::storage::read_from::get_all_from_storage;
        use crate::utils::test_utils::ComposerHomeGuard;
        let _home = ComposerHomeGuard::new()?;
        let id = "append_replaces_same_id";
        append_to_storage(&test_app(id, "1.0.0"))?;
        append_to_storage(&test_app(id, "2.0.0"))?;
        // Re-appending an id must upsert, never duplicate the entry
        let applications = get_all_from_storage()?;
        assert_eq!(1, applications.len());
        assert_eq!("2.0.0", get_application_by_id(id)?.version);
        Ok(())
    }

    #[test]
    #[serial]
    fn test_delete_keeps_other_applications() -> anyhow::Result<()> {
        use crate::utils::copy_file_utils::get_composer_directory;
        use crate::utils::test_utils::ComposerHomeGuard;
        let _home = ComposerHomeGuard::new()?;
        let (deleted, kept) = ("delete_keeps_deleted", "delete_keeps_kept");
        append_to_storage(&test_app(deleted, "1.0.0"))?;
        append_to_storage(&test_app(kept, "1.0.0"))?;
        let kept_directory = get_composer_directory()?.join(kept);
        std::fs::create_dir_all(&kept_directory)?;
        delete_application_by_id(deleted)?;
        // Only the requested app and its directory are removed
        assert!(!if_application_exists(deleted));
        assert_eq!(test_app(kept, "1.0.0"), get_application_by_id(kept)?);
        assert!(kept_directory.exists());
        Ok(())
    }

    #[test]
    #[serial]
    fn test_delete_does_not_exist() -> anyhow::Result<()> {
        let id = "delete_does_not_exist";
        // Delete the app
        let err = delete_application_by_id(id).unwrap_err();
        let actual_err = err.to_string();
        let expected_err = "Application with id 'delete_does_not_exist' not found, could not delete. Does it exist?".to_string();
        assert_eq!(expected_err, actual_err);
        Ok(())
    }
}
