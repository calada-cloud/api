use std::{error::Error as StdError, time::Duration};

use calada_common::CoreError;
use hyper_util::client::legacy;
use kube::Error;
use tokio::time::timeout;

use crate::domain::creation::CreationOutcome;

const ALREADY_EXISTS: u16 = 409;
const TOO_MANY_REQUESTS: u16 = 429;

pub enum KubernetesError {
    Client(Error),
    TimedOut,
}

pub enum CreationFailure {
    AlreadyExists,
    /// `NotCreated` or `Unknown`
    Other(CreationOutcome),
}

pub async fn within<T>(
    limit: Duration,
    request: impl Future<Output = Result<T, Error>>,
) -> Result<T, KubernetesError> {
    timeout(limit, request)
        .await
        .map_err(|_| KubernetesError::TimedOut)?
        .map_err(KubernetesError::Client)
}

impl KubernetesError {
    pub fn code(&self) -> Option<u16> {
        match self {
            Self::Client(Error::Api(status)) => Some(status.code),
            Self::Client(_) | Self::TimedOut => None,
        }
    }

    fn message(&self) -> String {
        match self {
            Self::Client(error) => format!("kubernetes: {error}"),
            Self::TimedOut => "kubernetes: no answer in time".into(),
        }
    }
}

impl From<KubernetesError> for CoreError {
    fn from(error: KubernetesError) -> Self {
        let message = error.message();
        match error {
            KubernetesError::Client(Error::Api(status))
                if (400..500).contains(&status.code) && status.code != TOO_MANY_REQUESTS =>
            {
                Self::Internal(message)
            }
            KubernetesError::Client(Error::SerdeError(_) | Error::BuildRequest(_)) => {
                Self::Internal(message)
            }
            _ => Self::Unavailable(message),
        }
    }
}

impl From<KubernetesError> for CreationFailure {
    fn from(error: KubernetesError) -> Self {
        let message = error.message();
        let refused = match &error {
            KubernetesError::TimedOut => false,
            KubernetesError::Client(Error::Api(status)) if status.code == ALREADY_EXISTS => {
                return Self::AlreadyExists;
            }
            KubernetesError::Client(Error::Api(status)) => (400..500).contains(&status.code),
            KubernetesError::Client(Error::BuildRequest(_) | Error::Auth(_)) => true,
            KubernetesError::Client(error) => never_connected(error),
        };
        Self::Other(if refused {
            CreationOutcome::NotCreated(error.into())
        } else {
            CreationOutcome::Unknown(message)
        })
    }
}

fn never_connected(error: &Error) -> bool {
    let mut cause: Option<&(dyn StdError + 'static)> = Some(error);
    while let Some(error) = cause {
        if let Some(error) = error.downcast_ref::<legacy::Error>() {
            return error.is_connect();
        }
        cause = error.source();
    }
    false
}
