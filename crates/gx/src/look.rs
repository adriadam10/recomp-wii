//! Textures looked at for a change on a thread of their own.
//!
//! A game does not say which textures it has rewritten, so each one in use is read whole once a
//! frame: 12 MB a frame in a baseball match, most of which the processor has to fetch from memory,
//! while the game waits. One that has been the same for a while is taken to still be, and looked at
//! here as the game goes on; the frame is not sent before all have been, and what did change is
//! made again and put in the place of the old one in the frame's draws (see
//! [`crate::CommandStream`]).

use crate::texture::{TextureKey, hash_bytes};
use std::sync::mpsc::{Receiver, Sender, channel};

/// Waking the thread takes as long as reading some of these: it is given about this many bytes at once.
const BATCH: usize = 1 << 20;

/// A texture to look at: its bytes in the console's memory, and the hash they had.
pub struct Look {
    pub key: TextureKey,
    pub data: &'static [u8],
    pub palette: Vec<u8>,
    pub hash: u64,
}

impl Look {
    fn changed(&self) -> bool {
        hash_bytes(self.data, hash_bytes(&self.palette, 0)) != self.hash
    }
}

#[derive(Default)]
pub struct Looks {
    batch: Vec<Look>,
    bytes: usize,
    /// Batches the thread has not answered yet.
    out: usize,
    thread: Option<Thread>,
}

/// The way to the thread, with a batch, and back, with those of it that had changed.
struct Thread {
    there: Sender<Vec<Look>>,
    back: Receiver<Vec<Look>>,
}

impl Looks {
    pub fn add(&mut self, look: Look) {
        self.bytes += look.data.len();
        self.batch.push(look);
        if self.bytes < BATCH {
            return;
        }
        self.bytes = 0;
        let thread = self.thread.get_or_insert_with(|| {
            let ((there, given), (answer, back)) = (channel::<Vec<Look>>(), channel());
            let work = move || {
                for mut batch in given {
                    batch.retain(Look::changed);
                    if answer.send(batch).is_err() {
                        break;
                    }
                }
            };
            std::thread::Builder::new().name("texture looks".into()).spawn(work).expect("a thread");
            Thread { there, back }
        });
        thread.there.send(std::mem::take(&mut self.batch)).expect("the thread that looks at textures");
        self.out += 1;
    }

    /// Those of the ones added since the last time that have changed, once all have been looked at.
    pub fn changed(&mut self) -> Vec<Look> {
        self.bytes = 0;
        // (The last few are not worth waking it for.)
        let mut changed = std::mem::take(&mut self.batch);
        changed.retain(Look::changed);
        if let Some(thread) = &self.thread {
            for _ in 0..std::mem::take(&mut self.out) {
                changed.append(&mut thread.back.recv().expect("the thread that looks at textures"));
            }
        }
        changed
    }
}
