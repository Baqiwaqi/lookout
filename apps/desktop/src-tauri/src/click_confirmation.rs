use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProposalId(u64);

impl ProposalId {
    pub(crate) fn token(self) -> String {
        self.0.to_string()
    }

    pub(crate) fn next() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(
            NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |id| id.checked_add(1))
                .expect("Click proposal IDs exhausted"),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DesktopPoint {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Control {
    pub window_id: u64,
    pub control_id: String,
}

#[derive(Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ClickProposal {
    pub id: ProposalId,
    pub control: Control,
    pub point: DesktopPoint,
}

pub trait ClickExecutor {
    type Error;

    fn control_at(&self, point: DesktopPoint) -> Option<Control>;
    fn click(&mut self, approved: ClickProposal) -> Result<(), Self::Error>;
}

#[derive(Debug, PartialEq, Eq)]
pub enum ConfirmError<E> {
    StaleProposal,
    TargetChanged,
    ExecutionFailed(E),
}

#[derive(Debug, PartialEq, Eq)]
pub struct AlreadyPending;

#[derive(Default)]
pub struct ClickConfirmation {
    pending: Option<ClickProposal>,
}

impl ClickConfirmation {
    pub fn propose(
        &mut self,
        control: Control,
        point: DesktopPoint,
    ) -> Result<ProposalId, AlreadyPending> {
        if self.pending.is_some() {
            return Err(AlreadyPending);
        }
        let id = ProposalId::next();
        self.pending = Some(ClickProposal { id, control, point });
        Ok(id)
    }

    pub fn pending(&self) -> Option<&ClickProposal> {
        self.pending.as_ref()
    }

    pub fn cancel(&mut self, id: ProposalId) -> bool {
        self.take(id).is_some()
    }

    pub fn confirm<T: ClickExecutor>(
        &mut self,
        id: ProposalId,
        executor: &mut T,
    ) -> Result<(), ConfirmError<T::Error>> {
        let proposal = self.take(id).ok_or(ConfirmError::StaleProposal)?;
        if executor.control_at(proposal.point).as_ref() != Some(&proposal.control) {
            return Err(ConfirmError::TargetChanged);
        }
        executor
            .click(proposal)
            .map_err(ConfirmError::ExecutionFailed)
    }

    fn take(&mut self, id: ProposalId) -> Option<ClickProposal> {
        self.pending.take_if(|proposal| proposal.id == id)
    }
}
