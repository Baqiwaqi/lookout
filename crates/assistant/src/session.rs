use crate::{Capture, Exchange, Model, Reply, TurnEvent, turn::run_turn};
use anyhow::Result;

const MAX_EXCHANGES: usize = 8;
const MAX_HISTORY_BYTES: usize = 16 * 1024;

struct TurnEventGuard<F: FnMut(TurnEvent)> {
    emit: F,
    finished: bool,
}

impl<F: FnMut(TurnEvent)> Drop for TurnEventGuard<F> {
    fn drop(&mut self) {
        if !self.finished {
            (self.emit)(TurnEvent::Cancelled);
        }
    }
}

#[derive(Default)]
pub struct Session {
    history: Vec<Exchange>,
}

impl Session {
    pub fn history(&self) -> &[Exchange] {
        &self.history
    }

    pub async fn ask(
        &mut self,
        model: &impl Model,
        source: Option<&impl Capture>,
        question: &str,
        mut on_event: impl FnMut(TurnEvent),
    ) -> Result<Reply> {
        on_event(TurnEvent::Started);
        let mut progress = TurnEventGuard {
            emit: on_event,
            finished: false,
        };
        let result = run_turn(model, source, &self.history, question, &mut progress.emit).await;
        let event = match &result {
            Ok(reply) => {
                self.remember(question, reply);
                TurnEvent::Completed
            }
            Err(_) => TurnEvent::Failed,
        };
        progress.finished = true;
        (progress.emit)(event);
        result
    }

    fn remember(&mut self, question: &str, reply: &Reply) {
        let answer = match reply {
            Reply::Answer(text) | Reply::Highlight { text, .. } => text,
        };
        let size = question.len() + answer.len();
        if size > MAX_HISTORY_BYTES {
            self.history.clear();
            return;
        }
        let mut total = size
            + self
                .history
                .iter()
                .map(|pair| pair.question.len() + pair.answer.len())
                .sum::<usize>();
        while self.history.len() >= MAX_EXCHANGES || total > MAX_HISTORY_BYTES {
            let oldest = self.history.remove(0);
            total -= oldest.question.len() + oldest.answer.len();
        }
        self.history.push(Exchange {
            question: question.to_owned(),
            answer: answer.to_owned(),
        });
    }
}
