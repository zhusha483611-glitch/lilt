use std::collections::HashSet;
use std::path::Path;

pub const SCAN_CONCURRENCY: usize = 6;

const SUPPORTED_AUDIO_EXTENSIONS: [&str; 8] =
    ["mp3", "flac", "m4a", "aac", "wav", "ogg", "opus", "wma"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ScanEntryKind {
    File,
    Directory,
    Other,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ScannableAudioFile {
    pub file_path: String,
    pub root_folder: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ScanEntryResult {
    Ignore,
    RecurseDirectory,
    AudioFile(ScannableAudioFile),
}

pub fn classify_entry(
    entry_name: &str,
    file_path: &str,
    root_folder: &str,
    kind: ScanEntryKind,
) -> ScanEntryResult {
    if entry_name.starts_with('.') {
        return ScanEntryResult::Ignore;
    }

    match kind {
        ScanEntryKind::Directory => ScanEntryResult::RecurseDirectory,
        ScanEntryKind::Other => ScanEntryResult::Ignore,
        ScanEntryKind::File => {
            let supported = Path::new(entry_name)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    SUPPORTED_AUDIO_EXTENSIONS
                        .iter()
                        .any(|supported| extension.eq_ignore_ascii_case(supported))
                });
            if !supported {
                return ScanEntryResult::Ignore;
            }
            ScanEntryResult::AudioFile(ScannableAudioFile {
                file_path: file_path.to_owned(),
                root_folder: root_folder.to_owned(),
            })
        }
    }
}

pub fn unique_audio_files(
    files: impl IntoIterator<Item = ScannableAudioFile>,
) -> Vec<ScannableAudioFile> {
    let mut seen = HashSet::new();
    files
        .into_iter()
        .filter(|file| seen.insert(file.file_path.clone()))
        .collect()
}
