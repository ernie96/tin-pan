//! The models, and running one on a chunk of a song.

use std::sync::Arc;

use rten::{NodeId, RunOptions, ThreadPool};
use rten_tensor::Tensor;
use rten_tensor::prelude::*;
use tinpan_core::fetch::Needed;

use super::spectrum::Spectrum;
use super::{Frame, Stems};

/// A model Tin Pan can use, and how it was trained to be given sound.
#[derive(Debug, PartialEq)]
pub struct Kind {
    /// The model's file, and where to get it.
    pub name: &'static str,
    pub model: Needed,
    /// The stems, in the order they come out.
    pub stems: &'static [&'static str],
    /// How many frames it's given at a time, how far apart those chunks start, and how long they fade.
    pub(super) chunk: usize,
    pub(super) step: usize,
    pub(super) fade: usize,
    pub(super) shape: Shape,
    /// It gives only the first stem, this much too quiet; the second is the rest of the song.
    pub(super) one_stem: Option<f32>,
}

/// The frequencies over time a model is given, and how it was trained to have them.
#[derive(Debug, PartialEq)]
pub(super) struct Shape {
    pub window: usize,
    pub bins: usize,
    pub columns: usize,
    /// How much is put before the chunk.
    pub before: usize,
    pub family: Family,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Family {
    /// The chunk's ends are mirrored, and each part of the numbers comes whole: left real, left imaginary, right real,
    /// right imaginary.
    Mdx,
    /// There's silence around the chunk, and the real and imaginary parts are side by side.
    ScFormer,
}

pub static KINDS: [Kind; 2] = [
    Kind {
        name: "UVR-MDX-NET-Inst_HQ_5.onnx",
        model: Needed {
            address: "https://github.com/TRvlvr/model_repo/releases/download/all_public_uvr_models/UVR-MDX-NET-Inst_HQ_5.onnx",
            size: 59_074_342,
            sha256: "811cb24095d865763752310848b7ec86aeede0626cb05749ab35350e46897000",
        },
        stems: &["Instrumental", "Vocals"],
        chunk: 261_120,
        step: 256_000,
        fade: 5_120,
        shape: Shape { window: 5_120, bins: 2_560, columns: 256, before: 2_560, family: Family::Mdx },
        one_stem: Some(1.01),
    },
    Kind {
        name: "scformer_fp16_musdb_moises_sdr_9.3759.onnx",
        model: Needed {
            address: "https://huggingface.co/FuouM/Sabitori_UVR/resolve/9b2a26d713ae4b49936f9ead29515ad715a22910/models/scformer_fp16_musdb_moises_sdr_9.3759-t348/model.onnx",
            size: 88_971_629,
            sha256: "25783fd7f78392e09537048de7193c88b6d94a353bd1a5dc4ae91ddfa802a306",
        },
        stems: &["Vocals", "Bass", "Drums", "Other"],
        chunk: 352_800,
        step: 176_400,
        fade: 35_280,
        shape: Shape { window: 4_096, bins: 2_048, columns: 348, before: 3_072, family: Family::ScFormer },
        one_stem: None,
    },
];

/// A chunk gains little from more threads than this; more chunks at the same time gain more, but each takes some hundred
/// megabytes of memory.
const THREADS_FOR_ONE: usize = 4;
const MOST_AT_ONCE: usize = 4;

pub(super) struct Model {
    pub kind: &'static Kind,
    network: rten::Model,
    input: NodeId,
    output: NodeId,
    spectrum: Spectrum,
    /// The processor's threads, shared out over the chunks that are split at the same time.
    pools: Vec<Arc<ThreadPool>>,
}

impl Model {
    pub fn load(kind: &'static Kind, file: Vec<u8>) -> Result<Self, String> {
        let network = rten::Model::load(file).map_err(|e| e.to_string())?;
        let (Some(&input), Some(&output)) = (network.input_ids().first(), network.output_ids().first()) else { return Err("the model has no way in or out".into()) };
        // Half of the processor, so the rest of the computer stays quick.
        let threads = std::thread::available_parallelism().map_or(1, |all| all.get().div_ceil(2));
        let pools = (threads / THREADS_FOR_ONE).clamp(1, MOST_AT_ONCE);
        Ok(Self { kind, network, input, output, spectrum: Spectrum::new(&kind.shape), pools: (0..pools).map(|_| Arc::new(ThreadPool::with_num_threads(threads / pools))).collect() })
    }

    /// How many chunks are split at the same time.
    pub fn at_once(&self) -> usize {
        self.pools.len()
    }

    /// The stems of each chunk, of which there are no more than `at_once`.
    pub fn run(&self, chunks: &[Vec<Frame>]) -> Result<Vec<Stems>, String> {
        std::thread::scope(|scope| {
            let running: Vec<_> = chunks.iter().zip(&self.pools).map(|(chunk, pool)| scope.spawn(|| self.run_one(chunk, pool))).collect();
            running.into_iter().map(|one| one.join().unwrap_or_else(|_| Err("it broke off".into()))).collect()
        })
    }

    fn run_one(&self, chunk: &[Frame], pool: &Arc<ThreadPool>) -> Result<Stems, String> {
        let shape = &self.kind.shape;
        let sizes: &[usize] = match shape.family {
            Family::Mdx => &[1, 4, shape.bins, shape.columns],
            Family::ScFormer => &[1, 2, shape.bins, shape.columns, 2],
        };
        let heard = Tensor::from_data(sizes, self.spectrum.of(chunk));
        let options = RunOptions::default().with_thread_pool(Some(pool.clone()));
        let [split] = self.network.run_n(vec![(self.input, heard.view().into())], [self.output], Some(options)).map_err(|e| e.to_string())?;
        let split: Tensor<f32> = split.try_into().map_err(|e| format!("{e:?}"))?;
        let split = split.to_vec();
        let one = 4 * shape.bins * shape.columns;
        let given = if self.kind.one_stem.is_some() { 1 } else { self.kind.stems.len() };
        if split.len() != one * given {
            return Err(format!("the model gave {} numbers, not {}", split.len(), one * given));
        }
        let mut stems: Stems = split.chunks_exact(one).map(|stem| self.spectrum.sound(stem, chunk.len())).collect();
        if let Some(gain) = self.kind.one_stem {
            stems[0].iter_mut().flatten().for_each(|side| *side *= gain);
            let rest = chunk.iter().zip(&stems[0]).map(|(all, stem)| [all[0] - stem[0], all[1] - stem[1]]).collect();
            stems.push(rest);
        }
        Ok(stems)
    }
}
