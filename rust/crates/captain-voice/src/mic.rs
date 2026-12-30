//! The microphone macOS uses by default. macOS asks the person for it the first time it is opened.

use std::sync::{Arc, Mutex, PoisonError};

use cpal::traits::{DeviceTrait as _, HostTrait as _, StreamTrait as _};
use cpal::{ErrorKind, Stream};

use crate::sound;
use crate::worker::{Failure, Recording};

struct Open {
    stream: Stream,
    heard: Arc<Mutex<Vec<f32>>>,
    channels: usize,
    rate: u32,
}

/// Opens the microphone; it listens until the recording is finished or dropped.
pub fn open() -> Result<Box<dyn Recording>, Failure> {
    let device = cpal::default_host()
        .default_input_device()
        .ok_or(Failure::NoMicrophone)?;
    let config = device.default_input_config().map_err(|e| failure(&e))?;
    let (channels, rate) = (usize::from(config.channels()), config.sample_rate());
    let heard = Arc::new(Mutex::new(Vec::new()));
    let into = Arc::clone(&heard);
    let stream = device
        .build_input_stream(
            config.into(),
            move |data: &[f32], _: &_| {
                into.lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend_from_slice(data);
            },
            // A microphone pulled out mid-sentence: what was heard until then is still used.
            |_| {},
            None,
        )
        .map_err(|e| failure(&e))?;
    stream.play().map_err(|e| failure(&e))?;
    Ok(Box::new(Open {
        stream,
        heard,
        channels,
        rate,
    }))
}

impl Recording for Open {
    fn started(&self) -> bool {
        self.heard
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|s| *s != 0.)
    }

    fn since(&self, from: usize) -> Vec<f32> {
        let first = sound::at_rate(from, self.rate) * self.channels;
        let heard = {
            let all = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            all.get(first..).unwrap_or_default().to_vec()
        };
        sound::at_model_rate(&sound::mono(&heard, self.channels), self.rate)
    }

    fn finish(self: Box<Self>) -> Vec<f32> {
        drop(self.stream);
        let heard = std::mem::take(&mut *self.heard.lock().unwrap_or_else(PoisonError::into_inner));
        sound::at_model_rate(&sound::mono(&heard, self.channels), self.rate)
    }
}

fn failure(e: &cpal::Error) -> Failure {
    match e.kind() {
        ErrorKind::PermissionDenied => Failure::NotAllowed,
        ErrorKind::DeviceNotAvailable => Failure::NoMicrophone,
        _ => Failure::Other(e.to_string()),
    }
}
