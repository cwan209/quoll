//! A video in the system's own player, with its controls, placed among the window's elements by GPUI.
//! A file may name others to play; the system follows no such name off this machine.

use std::path::Path;
use std::ptr::{self, NonNull};

use gpui_kit::{App, FocusHandle, Focusable as _, NativeView, Window};
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{AnyThread as _, MainThreadMarker};
use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep};
use objc2_av_foundation::{
    AVAssetImageGenerator, AVPlayer, AVPlayerItem, AVPlayerItemStatus, AVURLAsset,
};
use objc2_av_kit::{AVPlayerView, AVPlayerViewControlsStyle};
use objc2_core_media::{CMTime, CMTimeFlags};
use objc2_foundation::{NSDictionary, NSSize, NSString, NSURL};

use crate::video::Cover;

const START: CMTime = CMTime {
    value: 0,
    timescale: 1,
    flags: CMTimeFlags::Valid,
    epoch: 0,
};

/// A video in a window. Silent and gone from the window when dropped.
pub struct Player {
    native: NativeView,
    view: Retained<AVPlayerView>,
    playing: Retained<AVPlayer>,
}

impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}

impl Player {
    /// Shows `file`, not playing yet.
    ///
    /// # Errors
    ///
    /// Why there is no player, to tell the person.
    pub fn open(file: &Path, window: &mut Window, cx: &mut App) -> Result<Self, String> {
        let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
        let asset = asset(file).ok_or("the file's name makes no address")?;
        // SAFETY: see the module's comment in `mac`.
        let (view, playing) = unsafe {
            let player = AVPlayer::playerWithPlayerItem(
                Some(&AVPlayerItem::playerItemWithAsset(&asset, mtm)),
                mtm,
            );
            let view = AVPlayerView::new(mtm);
            view.setControlsStyle(AVPlayerViewControlsStyle::Inline);
            // The media keys stay with the person's music.
            view.setUpdatesNowPlayingInfoCenter(false);
            view.setPlayer(Some(&player));
            (view, player)
        };
        let ptr = NonNull::from(&*view).cast();
        // SAFETY: a live view that is in no window; only GPUI moves it from here on.
        let native = unsafe { NativeView::new(ptr, window, cx) }.map_err(|e| format!("{e:#}"))?;
        Ok(Self {
            native,
            view,
            playing,
        })
    }

    /// The element that shows it.
    #[must_use]
    pub fn element(&self) -> NativeView {
        self.native.clone()
    }

    /// The player takes the keys (space, arrows) only while this is focused, and a click alone does not
    /// focus it: its controls leave the keyboard where it was.
    #[must_use]
    pub fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.native.focus_handle(cx)
    }

    /// Plays on, or from the start when it had come to its end.
    pub fn play(&self) {
        // SAFETY: see the module's comment in `mac`.
        unsafe {
            let length = self.playing.currentItem().map(|item| item.duration());
            let length = length.and_then(milliseconds);
            let now = milliseconds(self.playing.currentTime());
            // It stops a little before the length it tells.
            if length.zip(now).is_some_and(|(all, now)| now + 100 >= all) {
                self.playing.seekToTime(START);
            }
            self.playing.play();
        }
    }

    /// Whether the system can play the file, once it knows, or why not.
    #[must_use]
    pub fn opened(&self) -> Option<Result<(), String>> {
        // SAFETY: see the module's comment in `mac`.
        unsafe {
            let item = self.playing.currentItem()?;
            match item.status() {
                AVPlayerItemStatus::ReadyToPlay => Some(Ok(())),
                AVPlayerItemStatus::Failed => {
                    let why = item.error().map(|e| e.localizedDescription().to_string());
                    Some(Err(why.unwrap_or_default()))
                }
                _ => None,
            }
        }
    }

    pub fn pause(&self) {
        // SAFETY: see the module's comment in `mac`.
        unsafe { self.playing.pause() };
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.pause();
        // SAFETY: see the module's comment in `mac`.
        unsafe { self.view.setPlayer(None) };
    }
}

/// A picture from near the start of `file`, at most `most` pixels wide and high. `None` when the system
/// can't read it. Takes a moment: not for the main thread.
#[must_use]
pub fn cover(file: &Path, most: (u32, u32)) -> Option<Cover> {
    autoreleasepool(|_| {
        let asset = asset(file)?;
        // SAFETY: the asset and its pictures may be used from any one thread, and stay on this one. The
        // null pointer is for a time nobody asks for.
        unsafe {
            #[allow(deprecated)] // the ways that do not wait are for the main thread
            let length = asset.duration();
            // To the nearest, as the player does.
            let seconds = (milliseconds(length)? + 500) / 1000;
            let pictures = AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset);
            pictures.setAppliesPreferredTrackTransform(true);
            pictures.setMaximumSize(NSSize::new(most.0.into(), most.1.into()));
            // This very moment, not the nearest that is quick to find: that is often the first.
            pictures.setRequestedTimeToleranceBefore(START);
            pictures.setRequestedTimeToleranceAfter(START);
            // A recording often begins with an empty screen.
            let early = CMTime {
                value: (length.value / 10).min(i64::from(length.timescale) * 3),
                ..length
            };
            #[allow(deprecated)]
            let picture = pictures
                .copyCGImageAtTime_actualTime_error(early, ptr::null_mut())
                .ok()?;
            let pixels = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &picture);
            let none = NSDictionary::<_, AnyObject>::new();
            let png =
                pixels.representationUsingType_properties(NSBitmapImageFileType::PNG, &none)?;
            Some(Cover {
                png: png.to_vec(),
                seconds,
            })
        }
    })
}

/// None for a time that is no number: the system could not read the file.
fn milliseconds(time: CMTime) -> Option<u64> {
    let told = time.flags.contains(CMTimeFlags::Valid)
        && !time.flags.intersects(CMTimeFlags::ImpliedValueFlagsMask);
    let (value, scale) = (
        u64::try_from(time.value).ok()?,
        u64::try_from(time.timescale).ok()?,
    );
    (told && scale > 0).then(|| value.saturating_mul(1000) / scale)
}

fn asset(file: &Path) -> Option<Retained<AVURLAsset>> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(file.to_str()?));
    // SAFETY: no options, so none of a wrong type. Without any the system follows no reference from a
    // file here to one on the network.
    Some(unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) })
}
