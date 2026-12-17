use bruhs_peel::companion::media::{Device, InputResult, Pending, Recording};

pub(super) fn device() -> Device {
    Device {
        document,
        permission,
        record,
    }
}

fn document() -> Pending<Option<String>> {
    Box::pin(async {
        let Some(file) = bruhs_device::pick_file(bruhs_device::Picker::Document)
            .await
            .map_err(|_| "Couldn’t open this document.")?
        else {
            return Ok(None);
        };
        let body = std::str::from_utf8(&file.bytes)
            .ok()
            .filter(|s| !s.contains('\0') && s.len() <= bruhs_models::mobile::RESPONSE_BYTES)
            .ok_or("Choose a UTF-8 text file up to 32 KiB.")?;
        Ok(Some(format!("{}\n{body}", file.name)))
    })
}

fn permission() -> Pending<()> {
    Box::pin(async {
        #[cfg(target_env = "sim")]
        {
            Err("Dictation is off in Simulator. Try it on your iPhone or iPad.")
        }
        #[cfg(not(target_env = "sim"))]
        {
            bruhs_device::authorize_dictation()
                .await
                .map_err(|_| "Allow offline speech recognition and microphone access to dictate.")
        }
    })
}

fn record() -> InputResult<Recording> {
    let recording =
        bruhs_device::Dictation::start().map_err(|_| "Offline dictation is unavailable.")?;
    Ok(Box::new(move || {
        Box::pin(async move {
            recording
                .finish()
                .await
                .map_err(|_| "The offline recognizer stopped.")
        })
    }))
}

#[cfg(all(feature = "peel-actions", not(test)))]
pub(super) fn answer_file(
    kind: bruhs_peel::companion::question::files::Kind,
) -> Pending<Option<bruhs_peel::companion::question::files::File>> {
    use bruhs_peel::companion::question::files::{File, Kind};
    Box::pin(async move {
        let picker = match kind {
            Kind::Document => bruhs_device::Picker::Document,
            Kind::Photo => bruhs_device::Picker::Photo,
        };
        bruhs_device::pick_file(picker)
            .await
            .map(|picked| {
                picked.map(|file| File {
                    name: file.name,
                    bytes: file.bytes,
                })
            })
            .map_err(|_| "Couldn’t open this attachment.")
    })
}
