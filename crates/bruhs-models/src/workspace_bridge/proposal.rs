use crate::WorkflowOperation;
use serde::{Deserialize, Serialize};

/// One ordered review unit, not authorization to execute any of its steps.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowProposal {
    pub title: String,
    pub operations: Vec<WorkflowOperation>,
}

impl WorkflowProposal {
    pub fn single(operation: WorkflowOperation) -> Self {
        Self {
            title: format!("MCP proposal — {}", operation.domain().label()),
            operations: vec![operation],
        }
    }

    /// Adapter support and current grants must also be checked by the app.
    pub fn validate(&self) -> Result<(), ProposalError> {
        if self.title.trim().is_empty() || self.title.len() > 4_096 {
            return Err(ProposalError::Title);
        }
        if self.operations.is_empty() || self.operations.len() > 128 {
            return Err(ProposalError::OperationCount);
        }
        if self
            .operations
            .iter()
            .any(|operation| !operation.is_valid())
        {
            return Err(ProposalError::InvalidOperation);
        }
        Ok(())
    }
}

/// Why a [`WorkflowProposal`] is not reviewable. The messages are shown to
/// the user as they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ProposalError {
    #[error("A workflow title of 1–4096 bytes is required.")]
    Title,
    #[error("A workflow must contain 1–128 ordered operations.")]
    OperationCount,
    #[error("Invalid operation payload. Nothing was changed.")]
    InvalidOperation,
}

#[cfg(test)]
mod tests;
