use calada_common::CoreError;
use sqlx::Error;

const CONNECTION_EXCEPTION: &str = "08";
const INSUFFICIENT_RESOURCES: &str = "53";
const OPERATOR_INTERVENTION: &str = "57";
const LOCK_NOT_AVAILABLE: &str = "55P03";

pub fn map_sqlx_error(error: Error) -> CoreError {
    if is_outage(&error) {
        CoreError::Unavailable(error.to_string())
    } else {
        CoreError::Internal(error.to_string())
    }
}

fn is_outage(error: &Error) -> bool {
    match error {
        Error::Io(_)
        | Error::Tls(_)
        | Error::PoolTimedOut
        | Error::PoolClosed
        | Error::WorkerCrashed => true,
        Error::Database(database) => database.code().is_some_and(|code| is_outage_code(&code)),
        _ => false,
    }
}

fn is_outage_code(code: &str) -> bool {
    code == LOCK_NOT_AVAILABLE
        || [
            CONNECTION_EXCEPTION,
            INSUFFICIENT_RESOURCES,
            OPERATOR_INTERVENTION,
        ]
        .iter()
        .any(|class| code.starts_with(class))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_that_cannot_be_reached_is_unavailable() {
        for error in [
            Error::PoolTimedOut,
            Error::PoolClosed,
            Error::Io(std::io::ErrorKind::ConnectionRefused.into()),
        ] {
            assert!(matches!(map_sqlx_error(error), CoreError::Unavailable(_)));
        }
    }

    #[test]
    fn a_row_that_does_not_decode_is_a_bug() {
        let error = Error::ColumnNotFound("name".into());
        assert!(matches!(map_sqlx_error(error), CoreError::Internal(_)));
    }

    #[test]
    fn postgres_codes_tell_an_outage_from_a_bug() {
        for code in ["08006", "53300", "57P01", "57014", "55P03"] {
            assert!(is_outage_code(code), "{code}");
        }
        for code in ["23505", "42P01", "55000"] {
            assert!(!is_outage_code(code), "{code}");
        }
    }
}
