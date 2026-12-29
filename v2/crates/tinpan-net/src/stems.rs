//! Stems made on this computer, without Suno and its credits: the song is split here (splitter), into files in the download
//! folder. The model that does it is fetched the first time.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use hound::{SampleFormat, WavSpec, WavWriter};
use rodio::Source;
use tinpan_core::api::SunoApi;
use tinpan_core::clip::SunoClip;
use tinpan_core::error::{Error, Result};
use tinpan_core::i18n::{t, tf};
use tinpan_core::{cleanup, files};

use crate::song_source::SongSource;
use crate::splitter::{self, Failed};
use crate::upload::WorkFolder;

pub use crate::splitter::{KINDS, Kind};

/// What the stems can be saved as.
pub const FORMATS: [&str; 2] = ["WAV", "MP3"];

/// How long Tin Pan waits, as it closes, for a job to stop and remove what it had made.
const CLOSE_WITHIN: Duration = Duration::from_secs(3);

/// Tin Pan is closing, and any job with it.
static CLOSING: AtomicBool = AtomicBool::new(false);
/// How many jobs haven't cleaned up after themselves yet.
static JOBS: AtomicUsize = AtomicUsize::new(0);

/// A song to split.
#[derive(Debug, Clone)]
pub struct StemJob {
    pub clip: Box<SunoClip>,
    /// Its downloaded file; without one, it's fetched as for playing.
    pub file: Option<PathBuf>,
    pub kind: &'static Kind,
    pub format: &'static str,
    /// Where the stems go (`stems_folder`).
    pub folder: PathBuf,
    pub going: Arc<Going>,
}

/// How a job is getting on, for the window, and the way to stop it.
#[derive(Debug, Default)]
pub struct Going {
    stop: AtomicBool,
    fetching: AtomicBool,
    percent: AtomicU8,
}

impl Going {
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }

    /// Whether the model is still coming, rather than the song being split.
    pub fn is_fetching(&self) -> bool {
        self.fetching.load(Ordering::Relaxed)
    }

    /// How much of that is done.
    pub fn percent(&self) -> u8 {
        self.percent.load(Ordering::Relaxed)
    }

    fn is_over(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || CLOSING.load(Ordering::Relaxed)
    }

    fn reached(&self, part: f64) {
        self.percent.store((part.clamp(0.0, 1.0) * 100.0) as u8, Ordering::Relaxed);
    }
}

/// Whether the model for these stems was fetched before.
pub fn is_here(kind: &Kind) -> bool {
    kind.model.is_at(&model_file(kind))
}

fn model_file(kind: &Kind) -> PathBuf {
    crate::download::kept_here("models").join(kind.name)
}

/// "Rain (1a2b3c4d) 2 stems", in the download folder: the two ways to split a song have a folder each.
pub fn stems_folder(downloads: &Path, clip: &SunoClip, kind: &Kind) -> PathBuf {
    let song = files::for_song(clip.title.as_deref(), &clip.id, "");
    downloads.join(format!("{} {} stems", song.trim_end_matches('.'), kind.stems.len()))
}

/// Makes a song's stems; false when it was stopped.
pub(super) fn make_stems(api: &SunoApi, job: &StemJob) -> Result<bool> {
    let couldnt = || Error::api(tf("Couldn't make the stems of {0}. Details are in the log.", &[&job.clip.display_title()]));
    // The window waits for an answer, whatever goes wrong with the model.
    catch_unwind(AssertUnwindSafe(|| split(api, job, &couldnt))).unwrap_or_else(|_| Err(couldnt()))
}

fn split(api: &SunoApi, job: &StemJob, couldnt: &dyn Fn() -> Error) -> Result<bool> {
    // Dropped last to first: the folder goes, then the job is over.
    let _job = Job::begin();
    let work = WorkFolder::new();
    let going = &job.going;
    // The stems are worked on among the temporary files, so it isn't the download folder that's at fault.
    let work_failed = |e: &dyn std::fmt::Display| {
        log::warn!("Working on stems: {e}");
        couldnt()
    };
    std::fs::create_dir_all(work.path()).map_err(|e| work_failed(&e))?;

    going.fetching.store(!is_here(job.kind), Ordering::Relaxed);
    let model = job.kind.model.get(&tinpan_core::update::client(), &model_file(job.kind), &|part| {
        going.reached(part);
        !going.is_over()
    })?;
    let Some(model) = model else { return Ok(false) };
    going.reached(0.0);
    going.fetching.store(false, Ordering::Relaxed);

    let couldnt_read = |e: String| {
        log::warn!("A song wasn't read for its stems: {e}");
        Error::api(tf("Couldn't read the file of {0}.", &[&job.clip.display_title()]))
    };
    let mut song = SongSource::new(crate::song_bytes(api, &job.clip, job.file.as_deref())?).map_err(couldnt_read)?;
    let rate = song.sample_rate().get();
    let length = song.total_duration().map(|total| total.as_secs_f64());
    let spec = WavSpec { channels: 2, sample_rate: rate, bits_per_sample: 16, sample_format: SampleFormat::Int };
    let wavs: Vec<PathBuf> = job.kind.stems.iter().map(|stem| work.path().join(format!("{stem}.wav"))).collect();
    let mut writers = wavs.iter().map(|wav| WavWriter::create(wav, spec)).collect::<hound::Result<Vec<_>>>().map_err(|e| work_failed(&e))?;

    let started = Instant::now();
    let mut seconds = 0.0;
    let split = splitter::split(job.kind, model, frames(&mut song), rate, &|| going.is_over(), &mut |stems| {
        for (stem, writer) in stems.iter().zip(&mut writers) {
            for side in stem.iter().flatten() {
                writer.write_sample((side.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16)?;
            }
        }
        seconds += stems[0].len() as f64 / f64::from(rate);
        going.reached(length.map_or(0.0, |length| seconds / length));
        Ok(())
    });
    match split {
        Ok(true) => {}
        Ok(false) => return Ok(false),
        Err(Failed::Save(e)) => return Err(work_failed(&e)),
        Err(Failed::Model(e)) => {
            log::warn!("The model {} failed: {e}", job.kind.name);
            return Err(couldnt());
        }
    }
    song.check_whole(seconds).map_err(couldnt_read)?;
    writers.into_iter().try_for_each(WavWriter::finalize).map_err(|e| work_failed(&e))?;
    log::info!("Made {} stems of {seconds:.0} seconds in {} seconds", wavs.len(), started.elapsed().as_secs());
    keep(job, &wavs, couldnt).map(|()| true)
}

/// Puts the stems in their folder, as "Rain (Vocals).wav", in the format asked for. Ones made before are replaced.
fn keep(job: &StemJob, wavs: &[PathBuf], couldnt: &dyn Fn() -> Error) -> Result<()> {
    let extension = job.format.to_lowercase();
    // All of them before any is moved, so a failure doesn't leave some of these beside some of the last ones.
    let made: Vec<PathBuf> = wavs.iter().map(|wav| wav.with_extension(&extension)).collect();
    for (wav, made) in wavs.iter().zip(&made).filter(|(wav, made)| wav != made) {
        crate::convert::to_mp3(wav, made).map_err(|e| {
            log::warn!("A stem didn't become an MP3: {e}");
            couldnt()
        })?;
    }
    std::fs::create_dir_all(&job.folder).map_err(couldnt_save)?;
    let title = files::clean(&start_of(&job.clip.display_title()));
    for (made, stem) in made.iter().zip(job.kind.stems) {
        cleanup::move_file(made, &job.folder.join(format!("{title} ({stem}).{extension}"))).map_err(couldnt_save)?;
    }
    Ok(())
}

/// As much of a title as goes into a stem's name: other programs don't open paths over 260 characters.
fn start_of(title: &str) -> String {
    const LONGEST: usize = 50;
    title.chars().take(LONGEST).collect()
}

/// A song's sound as left and right; one channel is both.
fn frames(song: &mut SongSource) -> impl Iterator<Item = [f32; 2]> {
    let channels = usize::from(song.channels().get());
    std::iter::from_fn(move || {
        let left = song.next()?;
        let right = if channels > 1 { song.next()? } else { left };
        (2..channels).for_each(|_| {
            song.next();
        });
        Some([left, right])
    })
}

fn couldnt_save(e: std::io::Error) -> Error {
    log::warn!("Saving stems: {e}");
    Error::Io(t("Couldn't save the stems. Check the download folder in Settings."))
}

/// Stops any job as Tin Pan closes, and gives it a moment to clean up.
pub fn close() {
    CLOSING.store(true, Ordering::Relaxed);
    let started = Instant::now();
    while JOBS.load(Ordering::Relaxed) > 0 && started.elapsed() < CLOSE_WITHIN {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A job, counted until it has cleaned up after itself.
struct Job;

impl Job {
    fn begin() -> Self {
        JOBS.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        JOBS.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip(title: &str) -> Box<SunoClip> {
        Box::new(SunoClip { id: "1a2b3c4d-5555-6666-7777-888899990000".into(), title: Some(title.into()), ..SunoClip::default() })
    }

    #[test]
    fn each_way_to_split_a_song_has_its_own_folder() {
        let folder = |kind| stems_folder(Path::new("x"), &clip("Rain: part 2"), kind);
        assert_eq!(folder(&KINDS[0]), Path::new("x").join("Rain_ part 2 (1a2b3c4d) 2 stems"));
        assert_eq!(folder(&KINDS[1]), Path::new("x").join("Rain_ part 2 (1a2b3c4d) 4 stems"));
    }

    #[test]
    fn stems_are_named_after_the_song_and_replace_the_last_ones() {
        let work = std::env::temp_dir().join(format!("tinpan-stems-{}", std::process::id()));
        std::fs::create_dir_all(&work).unwrap();
        for format in FORMATS {
            let folder = work.join(format);
            let job = StemJob { clip: clip("Rain: part 2"), file: None, kind: &KINDS[0], format, folder: folder.clone(), going: Arc::default() };
            for _ in 0..2 {
                let wavs: Vec<PathBuf> = job.kind.stems.iter().map(|stem| work.join(format!("{stem}.wav"))).collect();
                for wav in &wavs {
                    let mut writer = WavWriter::create(wav, WavSpec { channels: 2, sample_rate: 48_000, bits_per_sample: 16, sample_format: SampleFormat::Int }).unwrap();
                    (0..96_000).for_each(|i| writer.write_sample((i % 100) as i16 * 50).unwrap());
                    writer.finalize().unwrap();
                }
                keep(&job, &wavs, &|| Error::api("couldn't")).unwrap();
            }
            let mut names: Vec<String> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            let ending = format.to_lowercase();
            assert_eq!(names, [format!("Rain_ part 2 (Instrumental).{ending}"), format!("Rain_ part 2 (Vocals).{ending}")]);
            let made = SongSource::new(std::fs::read(folder.join(&names[0])).unwrap()).unwrap();
            assert_eq!((made.channels().get(), made.sample_rate().get()), (2, 48_000));
        }
        std::fs::remove_dir_all(work).unwrap();
    }
}
